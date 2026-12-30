// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.view.Choreographer
import android.view.WindowManager
import android.webkit.MimeTypeMap
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File

/** What the phone does for the app's pages; the Dart half is app/lib/platform/phone_services.dart. */
internal class SystemChannel(private val activity: Activity, messenger: BinaryMessenger, links: LinksChannel) :
    MethodChannel.MethodCallHandler {
    private val google = GoogleLogin(activity)
    private val loginPage = LoginPage(activity, links)
    private val owner = OwnerDialog(activity)
    private val files = FileDialogs(activity)
    private val photos = Photos(activity)
    private val secret = SecretClip(activity)

    /** What Dart wants out of screenshots, and out of the list of recent apps. */
    private var screenHidden = false
    private var hiddenInRecentApps = false

    init {
        MethodChannel(messenger, "org.usir.app/system").setMethodCallHandler(this)
    }

    /** Whether the answer was for a dialog from here. */
    fun onActivityResult(
        requestCode: Int,
        resultCode: Int,
        data: Intent?,
    ): Boolean =
        owner.onActivityResult(requestCode, resultCode) ||
            files.onActivityResult(requestCode, resultCode, data) ||
            loginPage.onActivityResult(requestCode, resultCode, data)

    fun onRequestPermissionsResult(requestCode: Int) = photos.onRequestPermissionsResult(requestCode)

    fun onStop() = secret.onStop()

    fun onWindowFocusChanged(hasFocus: Boolean) = secret.onWindowFocusChanged(hasFocus)

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "openInBrowser" -> result.success(openInBrowser(call.arguments as String))
            "logInToGoogle" -> google.show(call.argument<String>("clientId")!!, call.argument<String>("nonce")!!, result)
            "openLoginPage" ->
                loginPage.show(call.argument<String>("url")!!, call.argument<String>("website")!!, result::success)
            "openAppSettings" -> result.success(openAppSettings())
            "hideScreen" -> {
                screenHidden = call.arguments as Boolean
                hide { result.success(null) }
            }
            "hideInRecentApps" -> {
                hiddenInRecentApps = call.arguments as Boolean
                hide { result.success(null) }
            }
            "confirmOwner" -> owner.show(call.arguments as String, result::success)
            "copySecret" -> {
                secret.put(call.arguments as String)
                result.success(null)
            }
            "pickFile" -> files.pick(call.argument<String>("to")!!, call.argument<Number>("limit")?.toLong(), result)
            "pickPicture" -> files.pickPicture(call.argument<Number>("limit")!!.toLong(), result)
            "pickPictures" -> files.pickPictures(call.argument<List<String>>("to")!!, result)
            "keepFile" -> files.keep(call.argument<String>("path")!!, call.argument<String>("name")!!, result)
            "savePicture" -> photos.add(File(call.argument<String>("path")!!), call.argument<String>("name")!!, result)
            "openFile" -> result.success(openFile(File(call.arguments as String)))
            else -> result.notImplemented()
        }
    }

    private fun openInBrowser(url: String): Boolean {
        val page = webPage(url) ?: return false
        return activity.start(page.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun openAppSettings(): Boolean =
        activity.start(
            Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", activity.packageName, null),
            ),
        )

    /**
     * In the app that the user has for files like [file]. Not an app to install: it would be the
     * user's trust in this app that lets it in, and whoever sent the file made it.
     */
    private fun openFile(file: File): Boolean {
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase())
        if (type == "application/vnd.android.package-archive") return false
        return activity.start(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(SharedFiles.addressOf(file, activity), type ?: "application/octet-stream")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    private fun hide(done: () -> Unit) {
        val apart = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
        if (apart) activity.setRecentsScreenshotEnabled(!hiddenInRecentApps)
        // Android 7 goes on showing the picture that it has of the app when it may not take
        // another one, so there the app leaves the list as a whole.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
            val system = activity.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
            for (task in system.appTasks) {
                try {
                    task.setExcludeFromRecents(hiddenInRecentApps)
                } catch (_: IllegalArgumentException) {
                    // It has just ended, like that of a link (LinkActivity).
                }
            }
        }
        // Before Android 13 there is one switch for both.
        val secure = screenHidden || (hiddenInRecentApps && !apart)
        val flag = WindowManager.LayoutParams.FLAG_SECURE
        if (secure) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
        // The window takes it on with its next frame; a frame later that is done.
        val frames = Choreographer.getInstance()
        frames.postFrameCallback { frames.postFrameCallback { done() } }
    }
}
