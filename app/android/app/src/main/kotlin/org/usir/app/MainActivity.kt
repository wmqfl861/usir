// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.window.OnBackInvokedDispatcher
import android.window.SystemOnBackInvokedCallbacks
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import org.usir.app.camera.CameraChannel
import org.usir.app.push.PushChannel
import org.usir.app.voice.VoiceChannel

class MainActivity : FlutterActivity() {
    private lateinit var system: SystemChannel
    private lateinit var links: LinksChannel
    private lateinit var network: NetworkChannel
    private lateinit var camera: CameraChannel
    private lateinit var voice: VoiceChannel
    private lateinit var push: PushChannel

    // Called by super.onCreate.
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messenger = flutterEngine.dartExecutor.binaryMessenger
        PhoneChannel(this, messenger)
        UpdateChannel(this, messenger)
        links = LinksChannel(messenger)
        system = SystemChannel(this, messenger, links)
        network = NetworkChannel(this, messenger)
        camera = CameraChannel(this, messenger, flutterEngine.renderer)
        voice = VoiceChannel(this, messenger)
        push = PushChannel(this, messenger)
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        network.onCancel(null)
        camera.onCancel(null)
        voice.onCancel(null)
        push.close()
        super.cleanUpFlutterEngine(flutterEngine)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        leaveInOnePiece()
        super.onCreate(savedInstanceState)
        // Android makes the activity anew at times, with the intent from before.
        if (savedInstanceState == null) open(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        open(intent)
    }

    private fun open(intent: Intent) {
        links.open(intent)
        push.open(intent)
    }

    override fun onResume() {
        super.onResume()
        push.onResume()
    }

    override fun onPause() {
        push.onPause()
        super.onPause()
    }

    override fun onStop() {
        system.onStop()
        super.onStop()
    }

    /**
     * Leaves the app from its first page as the home button does, which is what Android has done
     * with other apps since version 12. Flutter would end this page, and everything would start
     * anew the next time.
     */
    override fun popSystemNavigator(): Boolean = moveTaskToBack(false)

    /**
     * The same from Android 16 on, which does it without asking Flutter: the app says beforehand
     * what there is to go back to. By itself it ends a page that a link or a notification has
     * opened. What Flutter registers later, for a page with one before it, goes first.
     */
    private fun leaveInOnePiece() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.BAKLAVA || !isTaskRoot) return
        onBackInvokedDispatcher.registerOnBackInvokedCallback(
            OnBackInvokedDispatcher.PRIORITY_DEFAULT,
            SystemOnBackInvokedCallbacks.moveTaskToBackCallback(this),
        )
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        system.onWindowFocusChanged(hasFocus)
    }

    override fun onActivityResult(
        requestCode: Int,
        resultCode: Int,
        data: Intent?,
    ) {
        if (!system.onActivityResult(requestCode, resultCode, data) && !push.onActivityResult(requestCode)) {
            super.onActivityResult(requestCode, resultCode, data)
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        system.onRequestPermissionsResult(requestCode)
        camera.onRequestPermissionsResult(requestCode)
        voice.onRequestPermissionsResult(requestCode)
        push.onRequestPermissionsResult(requestCode)
    }
}
