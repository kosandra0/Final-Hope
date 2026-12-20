package app.finalhope.messenger

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import java.io.File

/**
 * Makes a new file in Downloads for one that was received (saver_android.rs). It needs no
 * permission: the app can only reach files that it made itself. One file at a time.
 */
object Saver {
  private var uri: Uri? = null
  private var file: File? = null

  /** Returns a descriptor for writing. The caller closes it, and then calls [finish]. */
  @JvmStatic
  fun create(context: Context, name: String): Int {
    uri = null
    file = null
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return createInAppFolder(context, name)
    val ending = name.substringAfterLast('.', "").lowercase()
    val values =
      ContentValues().apply {
        put(MediaStore.MediaColumns.DISPLAY_NAME, name)
        put(
          MediaStore.MediaColumns.MIME_TYPE,
          MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending) ?: "application/octet-stream",
        )
        // Other apps see it only when it is complete.
        put(MediaStore.MediaColumns.IS_PENDING, 1)
      }
    val resolver = context.contentResolver
    val made = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: return -1
    uri = made
    val opened =
      try {
        resolver.openFileDescriptor(made, "w")
      } catch (_: Exception) {
        null
      }
    if (opened == null) resolver.delete(made, null, null)
    return opened?.detachFd() ?: -1
  }

  /** Before Android 10, shared Downloads would need access to all of the person's files. */
  private fun createInAppFolder(context: Context, name: String): Int {
    val folder = context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: return -1
    val stem = name.substringBeforeLast('.')
    val ending = if ('.' in name) "." + name.substringAfterLast('.') else ""
    val made =
      generateSequence(1) { it + 1 }
        .take(1000)
        .map { File(folder, if (it == 1) name else "$stem ($it)$ending") }
        .firstOrNull { it.createNewFile() } ?: return -1
    file = made
    return ParcelFileDescriptor.open(made, ParcelFileDescriptor.MODE_WRITE_ONLY).detachFd()
  }

  /** Returns where the file is now. */
  @JvmStatic
  fun finish(context: Context, keep: Boolean): String {
    file?.let {
      if (!keep) it.delete()
      return "Android/data/${context.packageName}/files/Download/${it.name}"
    }
    val made = uri ?: return ""
    val resolver = context.contentResolver
    if (!keep) {
      resolver.delete(made, null, null)
      return ""
    }
    val done = ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }
    resolver.update(made, done, null, null)
    // Android adds a number if there was already a file with this name.
    return resolver.query(made, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)?.use {
      if (it.moveToFirst()) it.getString(0) else null
    } ?: ""
  }
}
