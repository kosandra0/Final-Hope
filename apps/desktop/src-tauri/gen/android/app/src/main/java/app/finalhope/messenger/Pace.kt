package app.finalhope.messenger

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothProfile
import android.content.Context
import android.os.SystemClock

/**
 * How often the two radios of a link talk. Often is several times faster but uses more battery, so
 * it is asked for only while much is sent or received.
 */
@SuppressLint("MissingPermission") // Failures are caught: a link also works without this.
class Pace {
  private var gatt: BluetoothGatt? = null
  private var own = false
  private var fast = false
  private var since = 0L
  private var bytes = 0
  private var busyAt = 0L

  /** For a link this phone opened. */
  @Synchronized
  fun use(gatt: BluetoothGatt) {
    this.gatt = gatt
  }

  /**
   * For a link the other device opened. Only a `BluetoothGatt` can ask for another pace, so this
   * makes one on the same radio connection.
   */
  @Synchronized
  fun attach(context: Context, device: BluetoothDevice) {
    try {
      own = true
      gatt = device.connectGatt(context, false, Nothing(this), BluetoothDevice.TRANSPORT_LE)
    } catch (_: RuntimeException) {
      gatt = null
    }
  }

  @Synchronized
  fun moved(count: Int) {
    val now = SystemClock.elapsedRealtime()
    if (now - since > WINDOW_MS) {
      since = now
      bytes = 0
    }
    bytes += count
    if (bytes < MANY_BYTES) return
    busyAt = now
    if (!fast) fast = ask(BluetoothGatt.CONNECTION_PRIORITY_HIGH)
  }

  /** Call this every few seconds. */
  @Synchronized
  fun relax() {
    if (!fast || SystemClock.elapsedRealtime() - busyAt < REST_MS) return
    fast = false
    ask(BluetoothGatt.CONNECTION_PRIORITY_BALANCED)
  }

  @Synchronized
  fun end() {
    val old = gatt
    gatt = null
    fast = false
    if (!own) return
    try {
      old?.disconnect()
      old?.close()
    } catch (_: RuntimeException) {
      // Bluetooth was turned off, or the permission was taken away.
    }
  }

  private fun ask(priority: Int) =
    try {
      gatt?.requestConnectionPriority(priority) == true
    } catch (_: RuntimeException) {
      false
    }

  private class Nothing(private val pace: Pace) : BluetoothGattCallback() {
    override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
      if (newState != BluetoothProfile.STATE_CONNECTED) pace.end()
    }
  }

  private companion object {
    const val WINDOW_MS = 2_000L
    // In the slow pace a link can carry less than 1,000 bytes a second, so this must stay below.
    const val MANY_BYTES = 400
    const val REST_MS = 8_000L
  }
}
