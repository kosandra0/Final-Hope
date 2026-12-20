package app.finalhope.messenger

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothGattServer
import android.bluetooth.BluetoothGattServerCallback
import android.bluetooth.BluetoothGattService
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.BluetoothStatusCodes
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.location.LocationManager
import android.net.Uri
import android.os.Build
import android.os.ParcelUuid
import android.provider.Settings
import androidx.core.location.LocationManagerCompat
import java.util.UUID
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit

/**
 * The phone's side of a Bluetooth LE link: it is visible to nearby devices and
 * holds the GATT service they connect to; `BluetoothFinder` connects to others.
 * Only carries bytes. The rules are in
 * crates/finalhope-ble; Rust calls this from bluetooth_android.rs.
 */
@SuppressLint("MissingPermission") // start() checks it, and later failures are caught.
object Bluetooth {
  // The same numbers as `Problem` in bluetooth_android.rs.
  private const val REQUEST = 1
  private val SEARCHING =
    arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION)
  private const val WORKING = 0
  private const val UNSUPPORTED = 1
  private const val TURNED_OFF = 2
  private const val NOT_ALLOWED = 3
  private const val FAILED = 4

  const val SMALLEST_MTU = 23
  private const val LARGEST_VALUE = 512
  private const val INSTANCE_BYTES = 8
  private const val MAX_LINKS = 4
  private const val CONFIRM_SECONDS = 15L

  val SERVICE: UUID = uuid(1)
  private val INFO = uuid(2)
  private val TO_SERVICE = uuid(3)
  private val FROM_SERVICE = uuid(4)
  private val CALLER = uuid(5)
  /** The standard switch for notifications and indications. */
  val SWITCH: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")

  fun uuid(number: Int): UUID = UUID.fromString("4648000$number-7a6f-4c1e-9d52-1b8e60f3a2c7")

  /** `confirm`: the other device wants indications, like version 1.0.0. */
  private class Link(val id: Int, val device: BluetoothDevice, val confirm: Boolean) {
    val confirmed = Semaphore(0)
    val pace = Pace()
    @Volatile var open = true
  }

  private var context: Context? = null
  private var server: BluetoothGattServer? = null
  private var outgoing: BluetoothGattCharacteristic? = null
  private var nextId = 1
  private val links = HashMap<String, Link>()
  private val sizes = HashMap<String, Int>()
  /** Numbers given by devices that have not opened a link yet. */
  private val callers = HashMap<String, ByteArray>()
  @Volatile private var failed = false

  /** `caller` is empty if the device did not say. */
  @JvmStatic private external fun opened(id: Int, caller: ByteArray, address: String)
  @JvmStatic private external fun received(id: Int, bytes: ByteArray): Boolean
  @JvmStatic private external fun ended(id: Int)

  @JvmStatic
  @Synchronized
  fun start(context: Context, instance: ByteArray, info: ByteArray): Int {
    stop()
    this.context = context
    failed = false
    val problem = problem()
    if (problem != WORKING) return problem
    return try {
      val opened = manager(context)?.openGattServer(context, Callbacks(instance, info)) ?: return FAILED
      server = opened
      if (opened.addService(service())) WORKING else FAILED
    } catch (_: SecurityException) {
      NOT_ALLOWED
    }
  }

  @JvmStatic
  @Synchronized
  fun stop() {
    val old = server ?: return
    links.values.toList().forEach { end(it) }
    sizes.clear()
    callers.clear()
    try {
      manager(context)?.adapter?.bluetoothLeAdvertiser?.stopAdvertising(Advertising)
      old.close()
    } catch (_: RuntimeException) {
      // Bluetooth was turned off, or the permission was taken away.
    }
    server = null
  }

  /** Why Bluetooth can't be used, if so. Called every few seconds. */
  @JvmStatic
  fun problem(): Int {
    synchronized(this) { links.values.forEach { it.pace.relax() } }
    BluetoothFinder.relax()
    val context = context ?: return FAILED
    val adapter = manager(context)?.adapter
    return when {
      adapter == null ||
        !context.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE) -> UNSUPPORTED
      !permissions().all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED } ->
        NOT_ALLOWED
      !adapter.isEnabled -> TURNED_OFF
      !adapter.isMultipleAdvertisementSupported -> UNSUPPORTED
      failed -> FAILED
      else -> WORKING
    }
  }

  /** The most bytes one `send` can carry to this device. */
  @JvmStatic
  @Synchronized
  fun chunkSize(id: Int): Int {
    val link = find(id) ?: return SMALLEST_MTU - 3
    return minOf((sizes[link.device.address] ?: SMALLEST_MTU) - 3, LARGEST_VALUE)
  }

  /** Sends one value and waits until it is sent, or confirmed if the link wants that. */
  @JvmStatic
  fun send(id: Int, bytes: ByteArray, @Suppress("UNUSED_PARAMETER") confirm: Boolean): Boolean {
    val link = synchronized(this) { find(id) } ?: return false
    link.confirmed.drainPermits()
    link.pace.moved(bytes.size)
    if (!link.open || !indicate(link, bytes)) return false
    return link.confirmed.tryAcquire(CONFIRM_SECONDS, TimeUnit.SECONDS) && link.open
  }

  @JvmStatic
  @Synchronized
  fun close(id: Int) {
    val link = find(id) ?: return
    // Android may keep the radio link for other uses, so say that this one ended.
    indicate(link, ByteArray(0))
    end(link)
    try {
      server?.cancelConnection(link.device)
    } catch (_: SecurityException) {
      // Without the permission there is no connection either.
    }
  }

  private fun find(id: Int) = links.values.find { it.id == id }

  private fun end(link: Link) {
    if (links[link.device.address] === link) links.remove(link.device.address)
    link.open = false
    link.pace.end()
    link.confirmed.release()
    ended(link.id)
  }

  @Synchronized
  @Suppress("DEPRECATION") // The newer call exists only from Android 13.
  private fun indicate(link: Link, bytes: ByteArray): Boolean {
    val server = server ?: return false
    val outgoing = outgoing ?: return false
    return try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        server.notifyCharacteristicChanged(link.device, outgoing, link.confirm, bytes) ==
          BluetoothStatusCodes.SUCCESS
      } else {
        outgoing.value = bytes
        server.notifyCharacteristicChanged(link.device, outgoing, link.confirm)
      }
    } catch (_: RuntimeException) {
      false
    }
  }

  private fun manager(context: Context?) =
    context?.getSystemService(Context.BLUETOOTH_SERVICE) as BluetoothManager?

  /** Older versions of Android grant what is needed at install time. */
  private fun permissions() =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      arrayOf(
        Manifest.permission.BLUETOOTH_ADVERTISE,
        Manifest.permission.BLUETOOTH_CONNECT,
        Manifest.permission.BLUETOOTH_SCAN,
      )
    } else {
      emptyArray()
    }

  /**
   * What the person can do so that this device finds others: 0 nothing, 1 allow Bluetooth, 2 turn
   * it on, 3 allow the location, 4 turn on the location. Until Android 11, searching needs the last two.
   */
  @JvmStatic
  fun needs(context: Context): Int {
    val adapter = manager(context)?.adapter ?: return 0
    val old = Build.VERSION.SDK_INT < Build.VERSION_CODES.S
    val place = context.getSystemService(Context.LOCATION_SERVICE) as LocationManager?
    return when {
      !granted(context, permissions()) -> 1
      !adapter.isEnabled -> 2
      old && !granted(context, SEARCHING) -> 3
      old && place != null && !LocationManagerCompat.isLocationEnabled(place) -> 4
      else -> 0
    }
  }

  private fun granted(context: Context, names: Array<String>) =
    names.all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

  /** Asks for the next thing that is needed. Android shows the question, never this app. */
  @JvmStatic
  fun fix(context: Context) {
    val activity = Background.activity.get() ?: return
    activity.runOnUiThread { fix(activity, needs(context)) }
  }

  private fun fix(activity: Activity, need: Int) {
    try {
      when (need) {
        1 -> activity.requestPermissions(permissions(), REQUEST)
        2 ->
          activity.startActivityForResult(Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE), REQUEST)
        3 -> activity.requestPermissions(SEARCHING, REQUEST)
        4 -> activity.startActivity(Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS))
      }
    } catch (_: RuntimeException) {
      // The page keeps showing what is missing.
    }
  }

  /** The person answered Android's question about a permission. */
  fun answered(activity: Activity, request: Int, names: Array<String>) {
    if (request != REQUEST || names.isEmpty()) return
    if (granted(activity, names)) {
      fix(activity, needs(activity))
    } else if (names.none { activity.shouldShowRequestPermissionRationale(it) }) {
      // Android no longer asks, so only its settings can change this.
      val settings = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
      activity.startActivity(settings.setData(Uri.fromParts("package", activity.packageName, null)))
    }
  }

  /** The person answered whether Bluetooth should be turned on. */
  fun turnedOn(activity: Activity, request: Int, result: Int) {
    if (request == REQUEST && result == Activity.RESULT_OK) fix(activity, needs(activity))
  }

  private fun service(): BluetoothGattService {
    fun characteristic(id: UUID, properties: Int, permissions: Int) =
      BluetoothGattCharacteristic(id, properties, permissions)
    val toService =
      characteristic(
        TO_SERVICE,
        BluetoothGattCharacteristic.PROPERTY_WRITE or
          BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE,
        BluetoothGattCharacteristic.PERMISSION_WRITE,
      )
    val caller =
      characteristic(
        CALLER,
        BluetoothGattCharacteristic.PROPERTY_WRITE,
        BluetoothGattCharacteristic.PERMISSION_WRITE,
      )
    val info =
      characteristic(
        INFO,
        BluetoothGattCharacteristic.PROPERTY_READ,
        BluetoothGattCharacteristic.PERMISSION_READ,
      )
    val fromService =
      characteristic(
          FROM_SERVICE,
          BluetoothGattCharacteristic.PROPERTY_INDICATE or
            BluetoothGattCharacteristic.PROPERTY_NOTIFY,
          0,
        )
        .apply {
        addDescriptor(
          BluetoothGattDescriptor(
            SWITCH,
            BluetoothGattDescriptor.PERMISSION_READ or BluetoothGattDescriptor.PERMISSION_WRITE,
          )
        )
      }
    outgoing = fromService
    return BluetoothGattService(SERVICE, BluetoothGattService.SERVICE_TYPE_PRIMARY).apply {
      addCharacteristic(info)
      addCharacteristic(toService)
      addCharacteristic(fromService)
      addCharacteristic(caller)
    }
  }

  private object Advertising : AdvertiseCallback() {
    override fun onStartFailure(errorCode: Int) {
      failed = true
    }
  }

  private fun advertise(instance: ByteArray) {
    val settings =
      AdvertiseSettings.Builder()
        .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_BALANCED)
        .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_HIGH)
        .setConnectable(true)
        .build()
    // The device name is left out on purpose: it often holds a person's name.
    val data = AdvertiseData.Builder().addServiceData(ParcelUuid(SERVICE), instance).build()
    try {
      val advertiser = manager(context)?.adapter?.bluetoothLeAdvertiser
      if (advertiser == null) failed = true
      else advertiser.startAdvertising(settings, data, Advertising)
    } catch (_: RuntimeException) {
      failed = true
    }
  }

  private class Callbacks(private val instance: ByteArray, private val info: ByteArray) : BluetoothGattServerCallback() {
    override fun onServiceAdded(status: Int, service: BluetoothGattService) {
      if (status == BluetoothGatt.GATT_SUCCESS) advertise(instance) else failed = true
    }

    // Android also reports devices that are connected for other reasons, so a
    // link starts only when the other side turns on notifications or indications.
    override fun onConnectionStateChange(device: BluetoothDevice, status: Int, newState: Int) {
      if (newState != BluetoothProfile.STATE_DISCONNECTED) return
      synchronized(Bluetooth) {
        sizes.remove(device.address)
        callers.remove(device.address)
        links[device.address]?.let { end(it) }
      }
    }

    override fun onMtuChanged(device: BluetoothDevice, mtu: Int) {
      synchronized(Bluetooth) { sizes[device.address] = mtu }
    }

    override fun onCharacteristicReadRequest(
      device: BluetoothDevice,
      requestId: Int,
      offset: Int,
      characteristic: BluetoothGattCharacteristic,
    ) {
      val known = characteristic.uuid == INFO && offset == 0
      answer(device, requestId, known, if (known) info else null)
    }

    override fun onDescriptorReadRequest(
      device: BluetoothDevice,
      requestId: Int,
      offset: Int,
      descriptor: BluetoothGattDescriptor,
    ) {
      val value =
        when (synchronized(Bluetooth) { links[device.address] }?.confirm) {
          true -> BluetoothGattDescriptor.ENABLE_INDICATION_VALUE
          false -> BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
          null -> BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE
        }
      answer(device, requestId, offset == 0, value)
    }

    override fun onDescriptorWriteRequest(
      device: BluetoothDevice,
      requestId: Int,
      descriptor: BluetoothGattDescriptor,
      preparedWrite: Boolean,
      responseNeeded: Boolean,
      offset: Int,
      value: ByteArray,
    ) {
      val confirm = value.contentEquals(BluetoothGattDescriptor.ENABLE_INDICATION_VALUE)
      val on = confirm || value.contentEquals(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)
      var link: Link? = null
      var caller: ByteArray? = null
      val accepted =
        synchronized(Bluetooth) {
          links[device.address]?.let { end(it) }
          val room = links.size < MAX_LINKS && server != null
          if (on && room && !preparedWrite) {
            link = Link(nextId++, device, confirm).also { links[device.address] = it }
            caller = callers.remove(device.address)
          }
          !on || link != null
        }
      if (responseNeeded) answer(device, requestId, accepted, null)
      link?.let { new -> context?.let { new.pace.attach(it, device) } }
      link?.let { opened(it.id, caller ?: ByteArray(0), device.address) }
    }

    override fun onCharacteristicWriteRequest(
      device: BluetoothDevice,
      requestId: Int,
      characteristic: BluetoothGattCharacteristic,
      preparedWrite: Boolean,
      responseNeeded: Boolean,
      offset: Int,
      value: ByteArray,
    ) {
      val whole = !preparedWrite && offset == 0
      val link = synchronized(Bluetooth) { links[device.address] }
      val accepted =
        when (characteristic.uuid) {
          TO_SERVICE -> {
            link?.pace?.moved(value.size)
            whole && link != null && received(link.id, value)
          }
          CALLER -> {
            val known = whole && value.size == INSTANCE_BYTES
            if (known) synchronized(Bluetooth) { callers[device.address] = value }
            known
          }
          else -> false
        }
      if (responseNeeded) answer(device, requestId, accepted, null)
    }

    override fun onNotificationSent(device: BluetoothDevice, status: Int) {
      val link = synchronized(Bluetooth) { links[device.address] } ?: return
      if (status != BluetoothGatt.GATT_SUCCESS) link.open = false
      link.confirmed.release()
    }

    private fun answer(device: BluetoothDevice, requestId: Int, ok: Boolean, value: ByteArray?) {
      val status = if (ok) BluetoothGatt.GATT_SUCCESS else BluetoothGatt.GATT_FAILURE
      try {
        server?.sendResponse(device, requestId, status, 0, value)
      } catch (_: RuntimeException) {
        // The device left, or the permission was taken away.
      }
    }
  }
}
