package app.finalhope.messenger

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock

/**
 * Finds the position once, when the person asks for it (location_android.rs).
 * Only the GPS receiver is used: Android's other ways may ask a service on the internet.
 */
object Locator : LocationListener {
  private const val LIMIT_MS = 90_000L
  /** A position this new needs no new search. */
  private const val FRESH_NS = 60_000_000_000L
  private const val PERMISSION = Manifest.permission.ACCESS_FINE_LOCATION
  private const val REQUEST = 4

  private val main = Handler(Looper.getMainLooper())
  private val giveUp = Runnable { finish("none") }
  private var manager: LocationManager? = null
  @Volatile private var answer = "none"

  @JvmStatic
  fun start(context: Context): String {
    if (answer == "searching") return answer
    answer = "searching"
    if (context.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED) {
      search(context)
    } else {
      val activity = Background.activity.get()
      if (activity == null) {
        answer = "denied"
      } else {
        // Android 12 and later only offer the exact position together with the rough one.
        val both = arrayOf(PERMISSION, Manifest.permission.ACCESS_COARSE_LOCATION)
        activity.runOnUiThread { activity.requestPermissions(both, REQUEST) }
        // The question may never be answered.
        main.postDelayed(giveUp, LIMIT_MS)
      }
    }
    return answer
  }

  @JvmStatic fun state(@Suppress("UNUSED_PARAMETER") context: Context): String = answer

  /** The person answered Android's question. */
  fun answered(context: Context, request: Int) {
    if (request != REQUEST || answer != "searching") return
    if (context.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED) {
      search(context)
    } else {
      finish("denied")
    }
  }

  private fun search(context: Context) {
    main.post {
      main.removeCallbacks(giveUp)
      try {
        val manager = context.getSystemService(Context.LOCATION_SERVICE) as LocationManager
        val gps = LocationManager.GPS_PROVIDER
        val last = manager.takeIf { gps in it.allProviders }?.getLastKnownLocation(gps)
        if (!manager.isProviderEnabled(gps)) {
          answer = "off"
        } else if (
          last != null && SystemClock.elapsedRealtimeNanos() - last.elapsedRealtimeNanos < FRESH_NS
        ) {
          onLocationChanged(last)
        } else {
          this.manager = manager
          manager.requestLocationUpdates(gps, 0L, 0f, this, Looper.getMainLooper())
          main.postDelayed(giveUp, LIMIT_MS)
        }
      } catch (_: SecurityException) {
        finish("denied")
      } catch (_: RuntimeException) {
        finish("none")
      }
    }
  }

  override fun onLocationChanged(location: Location) {
    val accuracy = if (location.hasAccuracy()) location.accuracy.toInt().coerceIn(1, 100_000) else 100_000
    finish("${location.latitude} ${location.longitude} $accuracy ${location.time}")
  }

  private fun finish(result: String) {
    main.removeCallbacks(giveUp)
    manager?.removeUpdates(this)
    manager = null
    answer = result
  }

  override fun onProviderDisabled(provider: String) = finish("off")

  override fun onProviderEnabled(provider: String) = Unit

  // Android 10 and older call this; without it they would crash.
  @Deprecated("Only called by older versions of Android")
  override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) = Unit
}
