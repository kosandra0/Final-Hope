package app.finalhope.messenger

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import java.lang.ref.WeakReference

/** What Rust (background_android.rs) can ask of Android about running and notifying. */
object Background {
  private const val MESSAGES = "messages"
  private const val RUNNING = "running"
  private const val ALERTS = "alerts"
  private const val MESSAGE_NOTE = 1
  private const val ALERT_NOTE = 3
  const val RUNNING_NOTE = 2

  var activity = WeakReference<MainActivity>(null)
  @Volatile var visible = false
  private var asked = false

  /** Shows or removes the permanent notification that keeps the app working. */
  @JvmStatic
  fun setRunning(context: Context, running: Boolean) {
    val intent = Intent(context, BackgroundService::class.java)
    try {
      if (running) {
        askToNotify(context)
        ContextCompat.startForegroundService(context, intent)
      } else {
        context.stopService(intent)
      }
    } catch (_: RuntimeException) {
      // Android refuses when the app is not on screen. The next start tries again.
    }
  }

  /** Says only that something came: a locked screen may show this to anyone. */
  @JvmStatic
  fun arrived(context: Context, alert: Boolean) {
    if (visible) return
    val note =
      if (alert) {
        builder(context, ALERTS, R.string.note_alert).setCategory(NotificationCompat.CATEGORY_ALARM)
      } else {
        builder(context, MESSAGES, R.string.note_new_message)
          .setCategory(NotificationCompat.CATEGORY_MESSAGE)
      }
    try {
      NotificationManagerCompat.from(context)
        .notify(if (alert) ALERT_NOTE else MESSAGE_NOTE, note.setAutoCancel(true).build())
    } catch (_: SecurityException) {
      // The person does not want notifications.
    }
  }

  fun clearMessages(context: Context) =
    NotificationManagerCompat.from(context).run {
      cancel(MESSAGE_NOTE)
      cancel(ALERT_NOTE)
    }

  fun runningNote(context: Context): Notification =
    builder(context, RUNNING, R.string.note_running).setOngoing(true).setSilent(true).build()

  private fun builder(context: Context, channel: String, text: Int): NotificationCompat.Builder {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val (name, importance) =
        when (channel) {
          ALERTS -> R.string.channel_alerts to NotificationManager.IMPORTANCE_HIGH
          MESSAGES -> R.string.channel_messages to NotificationManager.IMPORTANCE_HIGH
          else -> R.string.channel_running to NotificationManager.IMPORTANCE_LOW
        }
      context
        .getSystemService(NotificationManager::class.java)
        .createNotificationChannel(NotificationChannel(channel, context.getString(name), importance))
    }
    val open =
      PendingIntent.getActivity(
        context,
        0,
        Intent(context, MainActivity::class.java),
        PendingIntent.FLAG_IMMUTABLE,
      )
    return NotificationCompat.Builder(context, channel)
      .setSmallIcon(R.drawable.ic_note)
      .setContentTitle(context.getString(R.string.app_name))
      .setContentText(context.getString(text))
      .setContentIntent(open)
  }

  private fun askToNotify(context: Context) {
    val activity = activity.get()
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || asked || activity == null) return
    val permission = Manifest.permission.POST_NOTIFICATIONS
    if (context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) return
    asked = true
    activity.runOnUiThread { activity.requestPermissions(arrayOf(permission), 2) }
  }

  /** Without this, Wi-Fi drops the searches of other devices to save power. */
  fun multicastLock(context: Context): WifiManager.MulticastLock =
    (context.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager)
      .createMulticastLock("finalhope:discovery")
      .apply { setReferenceCounted(false) }
}

/** Keeps the process alive while its notification is shown. The work is done in Rust. */
class BackgroundService : Service() {
  private val multicastLock by lazy { Background.multicastLock(this) }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val type =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
      } else {
        0
      }
    try {
      ServiceCompat.startForeground(
        this,
        Background.RUNNING_NOTE,
        Background.runningNote(this),
        type,
      )
      multicastLock.acquire()
    } catch (_: RuntimeException) {
      stopSelf()
    }
    // After Android ends the process there is nothing left for a new service to keep.
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    if (multicastLock.isHeld) multicastLock.release()
    super.onDestroy()
  }
}
