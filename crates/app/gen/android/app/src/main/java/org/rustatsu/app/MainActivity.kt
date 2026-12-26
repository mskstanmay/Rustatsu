package org.rustatsu.app

import android.os.Bundle
import android.view.KeyEvent
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  /** The volume keys turn pages while the reader asks for them. */
  override fun dispatchKeyEvent(event: KeyEvent): Boolean =
    DevicePlugin.onKey(event) || super.dispatchKeyEvent(event)
}
