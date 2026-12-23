// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        PhoneChannel(this, flutterEngine.dartExecutor.binaryMessenger)
    }
}
