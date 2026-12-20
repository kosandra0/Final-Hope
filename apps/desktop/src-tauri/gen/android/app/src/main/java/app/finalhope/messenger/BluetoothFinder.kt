package app.finalhope.messenger

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.BluetoothStatusCodes
import android.bluetooth.le.BluetoothLeScanner
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.ParcelUuid
import android.os.SystemClock
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * Finds other devices over Bluetooth LE and connects to them, the opposite role
 * of `Bluetooth`. Rust decides whom to connect to, in bluetooth_android.rs.
 */
@SuppressLint("MissingPermission") // search() checks it, and later failures are caught.
object BluetoothFinder {
  private const val WANTED_MTU = 517
  private const val STEP_SECONDS = 15L
  /** Android refuses apps that start searching too often. */
  private const val RETRY_MS = 10_000L
  private const val MAX_FOUND = 256

  private class Link(val id: Int) : BluetoothGattCallback() {
    /** The results of the operations, one at a time. */
    val results = LinkedBlockingQueue<Boolean>()
    val pace = Pace()
    @Volatile var gatt: BluetoothGatt? = null
    @Volatile var mtu = Bluetooth.SMALLEST_MTU
    @Volatile var info: ByteArray? = null
    @Volatile var open = true

    fun characteristic(number: Int): BluetoothGattCharacteristic? =
      gatt?.getService(Bluetooth.SERVICE)?.getCharacteristic(Bluetooth.uuid(number))

    /** Starts one operation and waits for its result. */
    @Synchronized
    fun step(start: (BluetoothGatt) -> Boolean): Boolean {
      val gatt = gatt ?: return false
      results.clear()
      return try {
        open && start(gatt) && results.poll(STEP_SECONDS, TimeUnit.SECONDS) == true && open
      } catch (_: RuntimeException) {
        false
      }
    }

    override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
      val connected =
        status == BluetoothGatt.GATT_SUCCESS && newState == BluetoothProfile.STATE_CONNECTED
      if (!connected) open = false
      results.offer(connected)
      if (!connected) ended(id)
    }

    override fun onMtuChanged(gatt: BluetoothGatt, size: Int, status: Int) {
      if (status == BluetoothGatt.GATT_SUCCESS) mtu = size
      results.offer(true)
    }

    override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
      results.offer(status == BluetoothGatt.GATT_SUCCESS)
    }

    @Deprecated("Android 13 and newer call the next one instead")
    @Suppress("DEPRECATION")
    override fun onCharacteristicRead(
      gatt: BluetoothGatt,
      characteristic: BluetoothGattCharacteristic,
      status: Int,
    ) = onCharacteristicRead(gatt, characteristic, characteristic.value ?: ByteArray(0), status)

    override fun onCharacteristicRead(
      gatt: BluetoothGatt,
      characteristic: BluetoothGattCharacteristic,
      value: ByteArray,
      status: Int,
    ) {
      info = value
      results.offer(status == BluetoothGatt.GATT_SUCCESS)
    }

    override fun onCharacteristicWrite(
      gatt: BluetoothGatt,
      characteristic: BluetoothGattCharacteristic,
      status: Int,
    ) {
      results.offer(status == BluetoothGatt.GATT_SUCCESS)
    }

    override fun onDescriptorWrite(
      gatt: BluetoothGatt,
      descriptor: BluetoothGattDescriptor,
      status: Int,
    ) {
      results.offer(status == BluetoothGatt.GATT_SUCCESS)
    }

    @Deprecated("Android 13 and newer call the next one instead")
    @Suppress("DEPRECATION")
    override fun onCharacteristicChanged(
      gatt: BluetoothGatt,
      characteristic: BluetoothGattCharacteristic,
    ) = onCharacteristicChanged(gatt, characteristic, characteristic.value ?: ByteArray(0))

    override fun onCharacteristicChanged(
      gatt: BluetoothGatt,
      characteristic: BluetoothGattCharacteristic,
      value: ByteArray,
    ) {
      pace.moved(value.size)
      if (!received(id, value)) ended(id)
    }
  }

  private var scanner: BluetoothLeScanner? = null
  private var triedAt = 0L
  private var nextId = 1
  /** Devices that are being connected to. Many adapters can't search at the same time. */
  private var dialling = 0
  private val links = HashMap<Int, Link>()
  /** Kept as objects: an address alone does not say what kind of address it is. */
  private val found = HashMap<String, BluetoothDevice>()

  /** `instance` is empty if the device does not advertise it. */
  @JvmStatic private external fun found(instance: ByteArray, address: String)
  /** Whether a device that says `info` is worth a link. */
  @JvmStatic private external fun accepts(instance: ByteArray, address: String, info: ByteArray): Boolean
  @JvmStatic private external fun received(id: Int, bytes: ByteArray): Boolean
  @JvmStatic private external fun ended(id: Int)

  private fun manager(context: Context) =
    context.getSystemService(Context.BLUETOOTH_SERVICE) as BluetoothManager?

  /**
   * Until Android 11, searching needs the location permission (see Bluetooth.needs). Without it
   * the phone can still be found by others.
   */
  private fun allowed(context: Context): Boolean {
    val permission =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) Manifest.permission.BLUETOOTH_SCAN
      else Manifest.permission.ACCESS_FINE_LOCATION
    return context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
  }

  /** Starts searching if it is possible and not running. Safe to call often. */
  @JvmStatic
  @Synchronized
  fun search(context: Context) {
    val now = SystemClock.elapsedRealtime()
    if (scanner != null || dialling > 0 || !allowed(context) || (triedAt != 0L && now - triedAt < RETRY_MS)) return
    triedAt = now
    // Not every adapter can fit service data in its advertisement.
    val service = ParcelUuid(Bluetooth.SERVICE)
    val filters =
      listOf(
        ScanFilter.Builder().setServiceData(service, ByteArray(0)).build(),
        ScanFilter.Builder().setServiceUuid(service).build(),
      )
    val settings = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_BALANCED).build()
    try {
      scanner =
        manager(context)?.adapter?.bluetoothLeScanner?.also {
          it.startScan(filters, settings, Scanning)
        }
    } catch (_: RuntimeException) {
      scanner = null
    }
  }

  /** Stops searching for a while. Links stay open. */
  @JvmStatic
  @Synchronized
  fun pause() {
    try {
      scanner?.stopScan(Scanning)
    } catch (_: RuntimeException) {
      // Bluetooth was turned off, or the permission was taken away.
    }
    scanner = null
  }

  @JvmStatic
  fun stop() {
    val open =
      synchronized(this) {
        pause()
        found.clear()
        links.keys.toList()
      }
    open.forEach { close(it) }
  }

  private object Scanning : ScanCallback() {
    override fun onScanResult(callbackType: Int, result: ScanResult) {
      val instance = result.scanRecord?.getServiceData(ParcelUuid(Bluetooth.SERVICE))
      synchronized(BluetoothFinder) {
        if (scanner == null) return
        if (found.size >= MAX_FOUND) found.clear()
        found[result.device.address] = result.device
      }
      found(instance ?: ByteArray(0), result.device.address)
    }

    override fun onScanFailed(errorCode: Int) {
      synchronized(BluetoothFinder) { scanner = null }
    }
  }

  /** Connects and prepares a link. Returns its number, or 0. `listen` opens it. */
  @JvmStatic
  fun dial(context: Context, instance: ByteArray, address: String, own: ByteArray): Int {
    val (link, device) =
      synchronized(this) {
        val device = found[address] ?: return 0
        pause()
        dialling++
        Link(nextId++).also { links[it.id] = it } to device
      }
    val ready =
      try {
        // Set before the first callback can need it.
        synchronized(link) {
          link.gatt = device.connectGatt(context, false, link, BluetoothDevice.TRANSPORT_LE)
        }
        link.results.poll(STEP_SECONDS, TimeUnit.SECONDS) == true &&
          link.step { it.requestMtu(WANTED_MTU) } &&
          link.step { it.discoverServices() } &&
          link.step { gatt -> link.characteristic(2)?.let { gatt.readCharacteristic(it) } == true } &&
          link.info?.let { accepts(instance, address, it) } == true &&
          // Version 1.0.0 does not have this one, and never searches either.
          link.characteristic(5).let { it == null || write(link, it, own, true) }
      } catch (_: RuntimeException) {
        false
      }
    synchronized(this) { dialling-- }
    if (ready) {
      link.gatt?.let { link.pace.use(it) }
      return link.id
    }
    close(link.id)
    return 0
  }

  /** Turns on notifications, or indications for version 1.0.0. This opens the link. */
  @JvmStatic
  @Suppress("DEPRECATION") // The newer call exists only from Android 13.
  fun listen(id: Int): Boolean {
    val link = find(id) ?: return false
    val incoming = link.characteristic(4) ?: return false
    val switch = incoming.getDescriptor(Bluetooth.SWITCH) ?: return false
    val quick = incoming.properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0
    val on =
      if (quick) BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
      else BluetoothGattDescriptor.ENABLE_INDICATION_VALUE
    return link.step { gatt ->
      gatt.setCharacteristicNotification(incoming, true) &&
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
          gatt.writeDescriptor(switch, on) == BluetoothStatusCodes.SUCCESS
        } else {
          switch.value = on
          gatt.writeDescriptor(switch)
        }
    }
  }

  @JvmStatic
  fun chunkSize(id: Int): Int = (find(id)?.mtu ?: Bluetooth.SMALLEST_MTU) - 3

  /** Sends one value. With `confirm`, waits until the other device confirms it. */
  @JvmStatic
  fun send(id: Int, bytes: ByteArray, confirm: Boolean): Boolean {
    val link = find(id) ?: return false
    val to = link.characteristic(3) ?: return false
    link.pace.moved(bytes.size)
    val quick = to.properties and BluetoothGattCharacteristic.PROPERTY_WRITE_NO_RESPONSE != 0
    return write(link, to, bytes, confirm || !quick)
  }

  @JvmStatic
  fun close(id: Int) {
    val link = synchronized(this) { links.remove(id) } ?: return
    link.open = false
    link.results.offer(false)
    link.pace.end()
    try {
      link.gatt?.disconnect()
      link.gatt?.close()
    } catch (_: RuntimeException) {
      // Without Bluetooth or the permission there is no connection either.
    }
    ended(id)
  }

  @Synchronized private fun find(id: Int) = links[id]

  /** Call this every few seconds. */
  @Synchronized fun relax() = links.values.forEach { it.pace.relax() }

  @Suppress("DEPRECATION") // The newer call exists only from Android 13.
  private fun write(
    link: Link,
    to: BluetoothGattCharacteristic,
    bytes: ByteArray,
    confirm: Boolean,
  ) =
    link.step { gatt ->
      val type =
        if (confirm) BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
        else BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        gatt.writeCharacteristic(to, bytes, type) == BluetoothStatusCodes.SUCCESS
      } else {
        to.writeType = type
        to.value = bytes
        gatt.writeCharacteristic(to)
      }
    }
}
