package org.rustatsu.app

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.provider.Settings
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class FullscreenArgs {
  var on: Boolean = false
}

@InvokeArg
class ReadingArgs {
  var volumeKeys: Boolean = false
  var keepAwake: Boolean = false
}

@InvokeArg
class BarsArgs {
  lateinit var colour: String
  var dark: Boolean = true
}

@InvokeArg
class AddressArgs {
  lateinit var uri: String
}

@InvokeArg
class UpdateArgs {
  lateinit var path: String
}

/** What the app needs from Android itself. Called by `platform.rs`. */
@TauriPlugin
class DevicePlugin(private val activity: Activity) : Plugin(activity) {

  companion object {
    private var volumeKeys = false
    private var page: WebView? = null

    /** Whether the reader used this key. */
    fun onKey(event: KeyEvent): Boolean {
      val delta = when (event.keyCode) {
        KeyEvent.KEYCODE_VOLUME_DOWN -> 1
        KeyEvent.KEYCODE_VOLUME_UP -> -1
        else -> return false
      }
      if (!volumeKeys) return false
      // A key that is kept pressed does not race through the chapter.
      if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) {
        page?.evaluateJavascript("window.dispatchEvent(new CustomEvent('volume', { detail: $delta }))", null)
      }
      return true
    }
  }

  override fun load(webView: WebView) {
    page = webView
    keepClearOfBars()
    webView.overScrollMode = View.OVER_SCROLL_NEVER
    // After Tauri's own callback, because the last one added is asked first.
    webView.post {
      (activity as AppCompatActivity).onBackPressedDispatcher.addCallback(activity, object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
          webView.evaluateJavascript("window.rustatsuBack ? window.rustatsuBack() : false") { handled ->
            // The app stays ready in the background instead of ending.
            if (handled != "true") activity.moveTaskToBack(true)
          }
        }
      })
    }
  }

  /** The page ends where the system's bars, the camera and the keyboard begin. Without bars it has the whole screen. */
  private fun keepClearOfBars() {
    val content = activity.findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val taken = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      view.setPadding(taken.left, taken.top, taken.right, taken.bottom)
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(content)
  }

  private fun bars(): WindowInsetsControllerCompat =
    WindowCompat.getInsetsController(activity.window, activity.window.decorView)

  @Command
  fun setFullscreen(invoke: Invoke) {
    val args = invoke.parseArgs(FullscreenArgs::class.java)
    activity.runOnUiThread {
      val bars = bars()
      bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      if (args.on) bars.hide(WindowInsetsCompat.Type.systemBars()) else bars.show(WindowInsetsCompat.Type.systemBars())
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        // Without this, Android leaves a wider black strip next to the camera.
        val attributes = activity.window.attributes
        attributes.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        activity.window.attributes = attributes
      }
      invoke.resolve()
    }
  }

  @Command
  fun setReading(invoke: Invoke) {
    val args = invoke.parseArgs(ReadingArgs::class.java)
    activity.runOnUiThread {
      volumeKeys = args.volumeKeys
      val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
      if (args.keepAwake) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
      invoke.resolve()
    }
  }

  @Command
  fun colourBars(invoke: Invoke) {
    val args = invoke.parseArgs(BarsArgs::class.java)
    activity.runOnUiThread {
      // The bars themselves are transparent; this is what lies behind them.
      activity.findViewById<View>(android.R.id.content).setBackgroundColor(Color.parseColor(args.colour))
      val bars = bars()
      bars.isAppearanceLightStatusBars = !args.dark
      bars.isAppearanceLightNavigationBars = !args.dark
      invoke.resolve()
    }
  }

  /** The name of a file the user picked. Its address does not say it. */
  @Command
  fun displayName(invoke: Invoke) {
    val uri = Uri.parse(invoke.parseArgs(AddressArgs::class.java).uri)
    val name = try {
      activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
      }
    } catch (e: Exception) {
      null
    }
    invoke.resolve(JSObject().apply { put("name", name) })
  }

  /** Asks the user to install the downloaded version. The system checks that it is signed with the same key. */
  @Command
  fun installUpdate(invoke: Invoke) {
    val file = File(invoke.parseArgs(UpdateArgs::class.java).path)
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !activity.packageManager.canRequestPackageInstalls()) {
        activity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}")))
        invoke.reject("Allow Rustatsu to install apps, then press the button again")
        return
      }
      val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", file)
      activity.startActivity(Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(uri, "application/vnd.android.package-archive")
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
      })
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.message ?: "The new version could not be installed")
    }
  }
}
