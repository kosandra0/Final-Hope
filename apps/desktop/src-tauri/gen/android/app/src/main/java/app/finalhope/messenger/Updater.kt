package app.finalhope.messenger

import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File

/** Opens Android's install screen for an APK the app has downloaded and checked. */
object Updater {
  @JvmStatic
  fun folder(context: Context): String = File(context.cacheDir, "updates").apply { mkdirs() }.absolutePath

  @JvmStatic
  fun install(context: Context, path: String) {
    val file = File(path)
    if (file.parentFile?.canonicalPath != File(folder(context)).canonicalPath) return
    val address = FileProvider.getUriForFile(context, "${context.packageName}.updates", file)
    val intent =
      Intent(Intent.ACTION_VIEW)
        .setDataAndType(address, "application/vnd.android.package-archive")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    val activity = Background.activity.get()
    if (activity != null) activity.runOnUiThread { activity.startActivity(intent) } else context.startActivity(intent)
  }
}
