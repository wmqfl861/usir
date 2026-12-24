// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PersistableBundle
import android.provider.Settings
import android.view.Choreographer
import android.view.WindowManager
import android.webkit.MimeTypeMap
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File

/** What the phone does for the app's pages; the Dart half is app/lib/platform/phone_services.dart. */
internal class SystemChannel(private val activity: Activity, messenger: BinaryMessenger) :
    MethodChannel.MethodCallHandler {
    private val owner = OwnerDialog(activity)
    private val files = FileDialogs(activity)
    private val photos = Photos(activity)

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
    ): Boolean = owner.onActivityResult(requestCode, resultCode) || files.onActivityResult(requestCode, resultCode, data)

    fun onRequestPermissionsResult(requestCode: Int) = photos.onRequestPermissionsResult(requestCode)

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "openInBrowser" -> result.success(openInBrowser(call.arguments as String))
            "openLoginPage" -> result.success(openLoginPage(call.arguments as String))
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
                copySecret(call.arguments as String)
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
        val page = view(url) ?: return false
        return start(page.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /**
     * In a tab of the browser over the app, which closes when the answer opens the app
     * ([LinksChannel.intent]). Browsers without such tabs open it as any other page.
     */
    private fun openLoginPage(url: String): String {
        val page = view(url) ?: return "noBrowser"
        // What makes it such a tab is that this is there; there is no session to join.
        page.putExtras(Bundle().apply { putBinder("android.support.customtabs.extra.SESSION", null) })
        return if (start(page)) "opened" else "noBrowser"
    }

    private fun openAppSettings(): Boolean =
        start(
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
        return start(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(SharedFiles.addressOf(file, activity), type ?: "application/octet-stream")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    /** Only for web pages: other addresses would let whoever wrote them start any app. */
    private fun view(url: String): Intent? {
        val uri = Uri.parse(url).normalizeScheme()
        if (uri.scheme != "https" && uri.scheme != "http") return null
        return Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)
    }

    private fun start(intent: Intent): Boolean =
        try {
            activity.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            false
        }

    private fun hide(done: () -> Unit) {
        val apart = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
        if (apart) activity.setRecentsScreenshotEnabled(!hiddenInRecentApps)
        // Before Android 13 there is one switch for both.
        val secure = screenHidden || (hiddenInRecentApps && !apart)
        val flag = WindowManager.LayoutParams.FLAG_SECURE
        if (secure) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
        // The window takes it on with its next frame; a frame later that is done.
        val frames = Choreographer.getInstance()
        frames.postFrameCallback { frames.postFrameCallback { done() } }
    }

    private fun copySecret(text: String) {
        val clip = ClipData.newPlainText("", text)
        // ClipDescription.EXTRA_IS_SENSITIVE of Android 13, which the keyboards and the systems
        // of some makers knew before.
        clip.description.extras =
            PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
        (activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(clip)
    }
}
