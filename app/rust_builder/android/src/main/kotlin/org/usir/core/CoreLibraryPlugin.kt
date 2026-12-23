// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.core

import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * Loads the core library when a Flutter engine starts, before any Dart code
 * runs, and tells Dart where the library keeps its data
 * (`app/lib/platform/data_directory.dart`).
 */
class CoreLibraryPlugin :
    FlutterPlugin,
    MethodChannel.MethodCallHandler {
    private lateinit var engine: FlutterPlugin.FlutterPluginBinding
    private lateinit var channel: MethodChannel

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        CoreLibrary.load(binding.applicationContext)
        engine = binding
        channel = MethodChannel(binding.binaryMessenger, "org.usir.core")
        channel.setMethodCallHandler(this)
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel.setMethodCallHandler(null)
    }

    override fun onMethodCall(
        call: MethodCall,
        result: MethodChannel.Result,
    ) {
        when (call.method) {
            "dataDirectory" -> result.success(CoreLibrary.dataDirectory(engine.applicationContext).path)
            else -> result.notImplemented()
        }
    }
}
