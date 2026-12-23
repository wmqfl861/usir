// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.content.Intent
import android.os.Bundle
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    private lateinit var system: SystemChannel
    private lateinit var links: LinksChannel
    private lateinit var network: NetworkChannel

    // Called by super.onCreate.
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messenger = flutterEngine.dartExecutor.binaryMessenger
        PhoneChannel(this, messenger)
        system = SystemChannel(this, messenger)
        links = LinksChannel(messenger)
        network = NetworkChannel(this, messenger)
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        network.onCancel(null)
        super.cleanUpFlutterEngine(flutterEngine)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Android makes the activity anew at times, with the intent from before.
        if (savedInstanceState == null) links.open(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        links.open(intent)
    }

    override fun onActivityResult(
        requestCode: Int,
        resultCode: Int,
        data: Intent?,
    ) {
        if (!system.onActivityResult(requestCode, resultCode, data)) {
            super.onActivityResult(requestCode, resultCode, data)
        }
    }
}
