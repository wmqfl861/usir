// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.Manifest
import android.app.Activity
import android.content.ContentValues
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.OutputStream

/** Adds pictures to the user's photos, in an album of the app's own. */
internal class Photos(private val activity: Activity) {
    /** What is to happen once the user has said whether the app may do that. */
    private var asking: (() -> Unit)? = null

    /** Answers with false when the user does not let the app. */
    fun add(
        picture: File,
        name: String,
        result: MethodChannel.Result,
    ) {
        val next = {
            if (mayAdd()) {
                result.answer(activity) {
                    add(picture, name)
                    true
                }
            } else {
                result.success(false)
            }
        }
        if (mayAdd() || asking != null) return next()
        asking = next
        activity.requestPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), REQUEST)
    }

    fun onRequestPermissionsResult(requestCode: Int) {
        if (requestCode != REQUEST) return
        asking?.invoke()
        asking = null
    }

    /** From Android 10 on every app may add to them. */
    private fun mayAdd() =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q ||
            activity.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) ==
            PackageManager.PERMISSION_GRANTED

    private fun add(picture: File, name: String) {
        val kinds = MimeTypeMap.getSingleton()
        val about = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(picture.path, about)
        val seen = about.outMimeType ?: throw FileFailure(FileFailure.UNREADABLE)
        val said = kinds.getMimeTypeFromExtension(File(name).extension.lowercase())
        // Other apps go by the ending. The system adds one that fits, but only from Android 10 on.
        val isNamed = said?.startsWith("image/") == true
        val ending = if (isNamed) null else kinds.getExtensionFromMimeType(seen)
        val named = listOfNotNull(name, ending).joinToString(".")
        val kind = said.takeIf { isNamed } ?: seen
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            store(picture, named, kind)
        } else {
            storeInDirectory(picture, named, kind)
        }
    }

    @RequiresApi(Build.VERSION_CODES.Q)
    private fun store(
        picture: File,
        name: String,
        kind: String,
    ) {
        val files = activity.contentResolver
        val about =
            ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                put(MediaStore.MediaColumns.MIME_TYPE, kind)
                put(MediaStore.MediaColumns.RELATIVE_PATH, "${Environment.DIRECTORY_PICTURES}/$ALBUM")
                // No other app sees it before all of it is there.
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
        val photos = MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        val entry = files.insert(photos, about) ?: throw FileFailure(FileFailure.NOT_WRITTEN)
        try {
            copy(picture) { files.openOutputStream(entry) ?: throw IOException("nowhere to write") }
            files.update(entry, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            runCatching { files.delete(entry, null, null) }
            throw e
        }
    }

    @Suppress("DEPRECATION")
    private fun storeInDirectory(
        picture: File,
        name: String,
        kind: String,
    ) {
        val album = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES), ALBUM)
        album.mkdirs()
        val ending = name.lastIndexOf('.').takeIf { it >= 0 } ?: name.length
        // There can be one of that name already.
        val names =
            generateSequence(0) { it + 1 }
                .map { if (it == 0) name else name.replaceRange(ending, ending, " ($it)") }
        val place = writing { names.map { File(album, it) }.first(File::createNewFile) }
        try {
            copy(picture) { FileOutputStream(place) }
        } catch (e: Exception) {
            place.delete()
            throw e
        }
        MediaScannerConnection.scanFile(activity.applicationContext, arrayOf(place.path), arrayOf(kind), null)
    }

    private fun copy(
        picture: File,
        to: () -> OutputStream,
    ) = reading { FileInputStream(picture) }.use { input -> writing { to().use(input::copyTo) } }

    private companion object {
        const val REQUEST = 0x0503
        const val ALBUM = "U社"
    }
}
