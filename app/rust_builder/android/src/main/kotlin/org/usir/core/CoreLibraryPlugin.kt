// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.core

import io.flutter.embedding.engine.plugins.FlutterPlugin

/** Loads the core library when a Flutter engine starts, before any Dart code runs. */
class CoreLibraryPlugin : FlutterPlugin {
    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        CoreLibrary.load(binding.applicationContext)
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) = Unit
}
