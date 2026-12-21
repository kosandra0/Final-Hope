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
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.provider.Settings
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
  private const val UPDATES = "updates"
  private const val UPDATE_NOTE = 4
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

  /**
   * Says that something came. Who sent it and what it says are there only if the person chose to
   * show them, and even then a locked screen shows only that something came, unless Android's own
   * settings allow more.
   */
  @JvmStatic
  fun arrived(context: Context, alert: Boolean, from: String?, text: String?) {
    if (visible) return
    fun plain() =
      if (alert) {
        builder(context, ALERTS, R.string.note_alert).setCategory(NotificationCompat.CATEGORY_ALARM)
      } else {
        builder(context, MESSAGES, R.string.note_new_message)
          .setCategory(NotificationCompat.CATEGORY_MESSAGE)
      }
    val note = plain()
    if (from != null || text != null) {
      if (from != null) note.setContentTitle(from)
      if (text != null) note.setContentText(text).setStyle(NotificationCompat.BigTextStyle().bigText(text))
      note.setVisibility(NotificationCompat.VISIBILITY_PRIVATE).setPublicVersion(plain().build())
    }
    try {
      NotificationManagerCompat.from(context)
        .notify(if (alert) ALERT_NOTE else MESSAGE_NOTE, note.setAutoCancel(true).build())
    } catch (_: SecurityException) {
      // The person does not want notifications.
    }
  }

  /** Opens Android's share sheet with a short text, such as a contact code. */
  @JvmStatic
  fun share(context: Context, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    val chooser = Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    val activity = activity.get()
    if (activity != null) activity.runOnUiThread { activity.startActivity(chooser) } else context.startActivity(chooser)
  }

  /** Says that a newer version can be installed from Settings. */
  @JvmStatic
  fun updateReady(context: Context, version: String) {
    val note =
      builder(context, UPDATES, R.string.note_update)
        .setContentText(context.getString(R.string.note_update, version))
        .setAutoCancel(true)
    try {
      NotificationManagerCompat.from(context).notify(UPDATE_NOTE, note.build())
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
          UPDATES -> R.string.channel_updates to NotificationManager.IMPORTANCE_DEFAULT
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

  /** Whether Android shows this app's notifications at all. */
  @JvmStatic
  fun notificationsAllowed(context: Context): Boolean =
    NotificationManagerCompat.from(context).areNotificationsEnabled()

  /** Whether Android's battery saving leaves this app alone. */
  @JvmStatic
  fun unrestricted(context: Context): Boolean =
    Build.VERSION.SDK_INT < Build.VERSION_CODES.M ||
      context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName)

  /** 0: this app's notification settings. 1: Android's question about battery limits. */
  @JvmStatic
  fun openSettings(context: Context, which: Int) {
    val intent =
      when {
        which == 1 && Build.VERSION.SDK_INT >= Build.VERSION_CODES.M ->
          Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${context.packageName}"))
        which == 0 && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O ->
          Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
        else -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
      }
    val activity = activity.get()
    try {
      if (activity != null) activity.runOnUiThread { activity.startActivity(intent) }
      else context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    } catch (_: RuntimeException) {
      // Some phones have no such screen; the app details screen always exists.
      context.startActivity(
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      )
    }
  }

  /** Asked once when the app opens, so messages can be announced while it is closed. */
  fun askToNotify(context: Context) {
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
