// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Build
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File

/**
 * Updates that the app brings itself; the Dart half is app/lib/platform/updates.dart. This is in
 * the app from the website. The one for the stores has a class of the same name with nothing in it.
 */
internal class UpdateChannel(private val activity: Activity, messenger: BinaryMessenger) :
    MethodChannel.MethodCallHandler {

    init {
        MethodChannel(messenger, "org.usir.app/updates").setMethodCallHandler(this)
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "installed" -> result.success(mapOf("versionCode" to versionCode(), "sdk" to Build.VERSION.SDK_INT))
            "install" -> {
                val apk = File(call.arguments as String)
                if (isThisApp(apk)) result.success(install(apk)) else result.error("other app", null, null)
            }
            else -> result.notImplemented()
        }
    }

    private fun versionCode(): Long {
        val app = activity.packageManager.getPackageInfo(activity.packageName, 0)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) return app.longVersionCode
        @Suppress("DEPRECATION")
        return app.versionCode.toLong()
    }

    /**
     * Whether [apk] is a version of this app. The system takes one only when it is signed like the
     * app that is there, but it would install any other app as well, whoever has signed that.
     */
    private fun isThisApp(apk: File): Boolean =
        activity.packageManager.getPackageArchiveInfo(apk.path, 0)?.packageName == activity.packageName

    /**
     * Has the system ask the user about [apk], which the core library has checked. The first time
     * the system also asks whether this app may install others, and leads to the setting. False on
     * a phone that lets nobody install apps.
     *
     * That is a task of its own: the system ends the app when it puts the new one in its place, and
     * Android 8 would take away the rest of the task, before the user has read that it is done. And
     * a new one each time: on Android 7 who has left that setting without going back would see it
     * again in place of the question.
     */
    private fun install(apk: File): Boolean {
        val intent = Intent(Intent.ACTION_VIEW)
            .setDataAndType(SharedFiles.addressOf(apk, activity), "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
        return try {
            activity.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            false
        }
    }
}
