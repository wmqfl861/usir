// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Process
import android.os.SystemClock
import android.util.Log
import android.view.WindowManager
import androidx.core.content.FileProvider
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import kotlin.concurrent.thread
import org.usir.core.CoreLibrary

/**
 * The files in two places of the cache directory, `res/xml/shared_files.xml`, each for the app that
 * the user hands it to.
 */
class SharedFiles : FileProvider() {
    companion object {
        fun addressOf(file: File, context: Context): Uri =
            FileProvider.getUriForFile(context, "${context.packageName}.shared", file)
    }
}

/** What the phone does for the app's pages; the Dart half is app/lib/platform/phone.dart. */
internal class PhoneChannel(private val activity: Activity, messenger: BinaryMessenger) :
    MethodChannel.MethodCallHandler {

    init {
        MethodChannel(messenger, "org.usir.app/phone").setMethodCallHandler(this)
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "model" -> result.success(model())
            "keyInHardware" -> keyInHardware(result)
            "sinceStart" -> result.success(SystemClock.elapsedRealtime() - Process.getStartElapsedRealtime())
            "keepScreenOn" -> {
                keepScreenOn(call.arguments as Boolean)
                result.success(null)
            }
            "share" -> {
                share(File(call.arguments as String))
                result.success(null)
            }
            else -> result.notImplemented()
        }
    }

    private fun model() = mapOf(
        "model" to "${Build.MANUFACTURER} ${Build.MODEL}",
        // The name of the build tells the makers' own systems apart.
        "system" to "Android ${Build.VERSION.RELEASE} (${Build.DISPLAY})",
        "kernel" to System.getProperty("os.version").orEmpty(),
    )

    /** Null when the system does not say. */
    private fun keyInHardware(result: MethodChannel.Result) {
        thread {
            val answer =
                try {
                    CoreLibrary.isKeyInHardware(activity.applicationContext)
                } catch (e: Exception) {
                    Log.w("usir-phone", "no word about the key", e)
                    null
                }
            activity.runOnUiThread { result.success(answer) }
        }
    }

    private fun keepScreenOn(on: Boolean) {
        val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (on) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
    }

    private fun share(file: File) {
        val uri = SharedFiles.addressOf(file, activity)
        val send = Intent(Intent.ACTION_SEND)
            .setType("application/octet-stream")
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        // The list of apps shows the name of the file from it.
        send.clipData = ClipData.newUri(activity.contentResolver, file.name, uri)
        activity.startActivity(Intent.createChooser(send, null))
    }
}
