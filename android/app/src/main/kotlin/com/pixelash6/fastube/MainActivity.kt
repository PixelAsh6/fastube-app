package com.pixelash6.fastube

import android.app.Activity
import android.os.Bundle
import android.view.Gravity
import android.widget.TextView

/// Placeholder shell until the Compose UI lands; the sync stack is
/// exercised through unit tests and the emulator first.
class MainActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val text = TextView(this).apply {
            text = "FasTUBE"
            gravity = Gravity.CENTER
        }
        setContentView(text)
    }
}
