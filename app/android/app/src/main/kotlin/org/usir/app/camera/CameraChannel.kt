// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.camera

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.pm.PackageManager
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import io.flutter.view.TextureRegistry

/**
 * The camera for the pages that scan QR codes, on while Dart listens; the Dart half is
 * app/lib/platform/phone_camera.dart.
 */
internal class CameraChannel(
    private val activity: Activity,
    messenger: BinaryMessenger,
    private val textures: TextureRegistry,
) : EventChannel.StreamHandler,
    MethodChannel.MethodCallHandler {
    private var events: EventChannel.EventSink? = null
    private var camera: Camera? = null
    private var isLooking = true

    init {
        EventChannel(messenger, "org.usir.app/camera/events").setStreamHandler(this)
        MethodChannel(messenger, "org.usir.app/camera").setMethodCallHandler(this)
    }

    /** With whether the user may be asked for the permission. */
    // The pages are made for a phone that is held against another one.
    @SuppressLint("UnsupportedChromeOsCameraSystemFeature")
    override fun onListen(
        arguments: Any?,
        events: EventChannel.EventSink,
    ) {
        this.events = events
        isLooking = true
        when {
            // One on the back.
            !activity.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA) -> say("missing")
            isAllowed() -> open()
            arguments as Boolean -> activity.requestPermissions(arrayOf(Manifest.permission.CAMERA), ALLOW)
            else -> say("notAllowed")
        }
    }

    override fun onCancel(arguments: Any?) {
        events = null
        camera?.close()
        camera = null
    }

    fun onRequestPermissionsResult(requestCode: Int) {
        if (requestCode != ALLOW || events == null || camera != null) return
        if (isAllowed()) open() else say("notAllowed")
    }

    override fun onMethodCall(
        call: MethodCall,
        result: MethodChannel.Result,
    ) {
        if (call.method != "look") return result.notImplemented()
        isLooking = call.arguments as Boolean
        camera?.isLooking = isLooking
        result.success(null)
    }

    private fun open() {
        camera = Camera(activity.applicationContext, textures) { events?.success(it) }.also { it.isLooking = isLooking }
    }

    private fun say(state: String) = events?.success(mapOf("what" to state))

    private fun isAllowed(): Boolean =
        activity.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

    private companion object {
        /** Any number below 65536 that no other dialog has. */
        const val ALLOW = 4400
    }
}
