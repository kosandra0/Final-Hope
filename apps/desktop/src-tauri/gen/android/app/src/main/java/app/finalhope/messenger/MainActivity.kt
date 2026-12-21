package app.finalhope.messenger

import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.view.View
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.lang.ref.WeakReference

class MainActivity : TauriActivity() {
  private val multicastLock by lazy { Background.multicastLock(this) }

  override fun onRequestPermissionsResult(request: Int, names: Array<String>, results: IntArray) {
    super.onRequestPermissionsResult(request, names, results)
    Locator.answered(this, request)
    Bluetooth.answered(this, request, names)
  }

  override fun onStart() {
    super.onStart()
    Background.visible = true
    Background.clearMessages(this)
    Background.askToNotify(this)
    multicastLock.acquire()
  }

  override fun onStop() {
    multicastLock.release()
    Background.visible = false
    super.onStop()
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    val bars = SystemBarStyle.dark(Color.TRANSPARENT)
    enableEdgeToEdge(bars, bars)
    Background.activity = WeakReference(this)
    super.onCreate(savedInstanceState)
    // Keep the page clear of the system bars, the camera cutout and the keyboard.
    ViewCompat.setOnApplyWindowInsetsListener(findViewById<View>(android.R.id.content)) { view, insets ->
      val space =
        insets.getInsets(
          WindowInsetsCompat.Type.systemBars() or
            WindowInsetsCompat.Type.displayCutout() or
            WindowInsetsCompat.Type.ime()
        )
      view.setPadding(space.left, space.top, space.right, space.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  @Deprecated("The replacement needs a callback that is registered before the question")
  override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
    @Suppress("DEPRECATION") super.onActivityResult(requestCode, resultCode, data)
    Bluetooth.turnedOn(this, requestCode, resultCode)
  }
}
