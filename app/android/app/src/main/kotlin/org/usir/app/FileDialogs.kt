// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import kotlin.concurrent.thread

/**
 * The system's dialogs in which the user chooses a file or pictures and says where to keep a
 * file. The files can have many gigabytes, so they are copied piece by piece, in a thread of
 * their own.
 */
internal class FileDialogs(private val activity: Activity) {
    /** Copies from or to what the user has chosen, and gives the answer for Dart. */
    private class Waiting(
        val result: MethodChannel.Result,
        val closed: Any?,
        val copy: (List<Uri>) -> Any?,
    )

    /** What is to happen once the user has chosen, while a dialog is open. */
    private var waiting: Waiting? = null

    /** Which dialog that is: [REQUEST] or the number after it. */
    private var open = 0

    private val files get() = activity.contentResolver

    /** Copies a file of the user's to [to] and answers with its name, or with null. */
    fun pick(
        to: String,
        limit: Long?,
        result: MethodChannel.Result,
    ) {
        show(Waiting(result, closed = null) { copyIn(it.first(), File(to), limit) }, documents("*/*"))
    }

    /** Answers with the bytes of one of the user's pictures, or with null. */
    fun pickPicture(
        limit: Long,
        result: MethodChannel.Result,
    ) {
        show(Waiting(result, closed = null) { bytesOf(it.first(), limit) }, pictures(), documents("image/*"))
    }

    /**
     * Copies the pictures that the user chooses to [to], where there is a place for as many as the
     * user may choose. Answers with what has become of them, or with null.
     */
    fun pickPictures(
        to: List<String>,
        result: MethodChannel.Result,
    ) {
        val several =
            pictures()
                .apply { if (to.size > 1) putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, to.size) }
                // They get numbers, from Android 15 on.
                .putExtra("android.provider.extra.PICK_IMAGES_IN_ORDER", true)
        val files = documents("image/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, to.size > 1)
        show(Waiting(result, closed = null) { copyPictures(it, to.map(::File)) }, several, files)
    }

    /**
     * Came with Android 13; before that there are [documents]. Neither needs a permission: the app
     * sees only what the user chooses.
     */
    private fun pictures() = Intent(MediaStore.ACTION_PICK_IMAGES).setType("image/*")

    private fun documents(type: String) =
        Intent(Intent.ACTION_OPEN_DOCUMENT).setType(type).addCategory(Intent.CATEGORY_OPENABLE)

    /** Copies the file at [path] to where the user wants it; false when that is nowhere. */
    fun keep(
        path: String,
        name: String,
        result: MethodChannel.Result,
    ) {
        val dialog =
            Intent(Intent.ACTION_CREATE_DOCUMENT)
                // Of another type, the system would add an ending of that type to the name.
                .setType("application/octet-stream")
                .putExtra(Intent.EXTRA_TITLE, name)
                .addCategory(Intent.CATEGORY_OPENABLE)
        show(Waiting(result, closed = false) { copyOut(File(path), it.first()) }, dialog)
    }

    /** Whether it was the answer to one of these dialogs. */
    fun onActivityResult(
        requestCode: Int,
        resultCode: Int,
        data: Intent?,
    ): Boolean {
        if (requestCode !in REQUEST..REQUEST + 1) return false
        if (requestCode != open) return true
        val waiting = waiting ?: return true
        this.waiting = null
        val chosen = if (resultCode == Activity.RESULT_OK) chosen(data) else emptyList()
        if (chosen.isEmpty()) {
            waiting.result.success(waiting.closed)
            return true
        }
        thread {
            val outcome = runCatching { waiting.copy(chosen) }
            activity.runOnUiThread {
                outcome.fold(waiting.result::success) {
                    val code = (it as? FileFailure)?.code ?: NOT_WRITTEN
                    // What it says can have the name of the file.
                    waiting.result.error(code, (it.cause ?: it).javaClass.name, null)
                }
            }
        }
        return true
    }

    /** Several are in the one place, a single one may be only in the other. */
    private fun chosen(data: Intent?): List<Uri> {
        val several = data?.clipData ?: return listOfNotNull(data?.data)
        return List(several.itemCount) { several.getItemAt(it).uri }
    }

    /** Opens the first of [dialogs] that this phone has. */
    private fun show(
        next: Waiting,
        vararg dialogs: Intent,
    ) {
        if (waiting != null) return next.result.success(next.closed)
        for ((at, dialog) in dialogs.withIndex()) {
            try {
                // Each has its own number: for one that the phone does not have, the system also
                // sends the answer of a user who has closed it.
                activity.startActivityForResult(dialog, REQUEST + at)
                waiting = next
                open = REQUEST + at
                return
            } catch (_: ActivityNotFoundException) {
                // Then the next one.
            }
        }
        next.result.error("USIR_CLIENT_UNSUPPORTED", "no app has this dialog", null)
    }

    private fun copyIn(
        from: Uri,
        to: File,
        limit: Long?,
    ): String {
        try {
            val name = reading { nameOf(from) }
            copy(from, to, limit)
            return name
        } catch (e: Exception) {
            to.delete()
            throw e
        }
    }

    private fun copy(
        from: Uri,
        to: File,
        limit: Long?,
    ) = open(from).use { input ->
        FileOutputStream(to).use { output ->
            pieces(input, limit) { piece, size -> writing { output.write(piece, 0, size) } }
        }
    }

    /** One after the other. What cannot be read is only counted. */
    private fun copyPictures(
        from: List<Uri>,
        to: List<File>,
    ): Map<String, Any> {
        val copies = mutableListOf<Map<String, Any>>()
        val chosen = from.take(to.size)
        try {
            for (picture in chosen) {
                val copy = to[copies.size]
                try {
                    copy(picture, copy, limit = null)
                    makeReadable(copy)
                    copies += mapOf("path" to copy.path, "bytes" to copy.length())
                } catch (e: FileFailure) {
                    if (e.code != UNREADABLE) throw e
                }
            }
        } catch (e: Exception) {
            to.forEach(File::delete)
            throw e
        }
        // Of one that could not be read.
        to.getOrNull(copies.size)?.delete()
        return mapOf(
            "pictures" to copies,
            "unreadable" to chosen.size - copies.size,
            // The older dialog lets the user choose any number.
            "tooMany" to from.size - chosen.size,
        )
    }

    /** Makes a JPEG file of [picture] unless the core library knows its format. */
    private fun makeReadable(picture: File) {
        val start = ByteArray(12)
        FileInputStream(picture).use { it.read(start) }
        val signature = String(start, Charsets.ISO_8859_1)
        if (formats.any(signature::startsWith) || signature.startsWith("WEBP", 8)) return
        // Android can do that from 9 on.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) throw FileFailure(UNREADABLE)
        val jpeg = ByteArrayOutputStream()
        reading {
            val source = ImageDecoder.createSource(picture)
            val upright =
                ImageDecoder.decodeBitmap(source) { decoder, about, _ ->
                    decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val points = about.size.width.toLong() * about.size.height
                    decoder.setTargetSampleSize((1..32).first { points / (it * it) <= MOST_POINTS })
                }
            upright.compress(Bitmap.CompressFormat.JPEG, 90, jpeg)
        }
        writing { picture.writeBytes(jpeg.toByteArray()) }
    }

    private fun bytesOf(
        file: Uri,
        limit: Long,
    ): ByteArray {
        val bytes = ByteArrayOutputStream()
        open(file).use { input -> pieces(input, limit) { piece, size -> bytes.write(piece, 0, size) } }
        return bytes.toByteArray()
    }

    private fun open(file: Uri): InputStream =
        reading { files.openInputStream(file) ?: throw IOException("nothing to read") }

    /** Hands on what is in [input] piece by piece, each with its size. */
    private fun pieces(
        input: InputStream,
        limit: Long?,
        next: (ByteArray, Int) -> Unit,
    ) {
        var size = 0L
        val piece = ByteArray(PIECE)
        while (true) {
            val read = reading { input.read(piece) }
            if (read < 0) break
            size += read
            if (limit != null && size > limit) throw FileFailure("USIR_APP_FILE_TOO_LARGE")
            next(piece, read)
        }
    }

    private fun nameOf(file: Uri): String =
        files.query(file, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }.orEmpty()

    private fun copyOut(
        from: File,
        to: Uri,
    ): Boolean {
        try {
            FileInputStream(from).use { input ->
                // Empties a file that is there already.
                val target = files.openFileDescriptor(to, "wt") ?: throw IOException("nowhere to write")
                ParcelFileDescriptor.AutoCloseOutputStream(target).use { output ->
                    writing {
                        input.copyTo(output, PIECE)
                        sync(target)
                    }
                    // What went wrong in the app that stores the file, for example in a cloud.
                    target.checkError()
                }
            }
            return true
        } catch (e: Exception) {
            runCatching { DocumentsContract.deleteDocument(files, to) }
            throw e
        }
    }

    /** The user may pull out a memory stick as soon as the app says that the file is there. */
    private fun sync(file: ParcelFileDescriptor) {
        try {
            Os.fsync(file.fileDescriptor)
        } catch (e: ErrnoException) {
            // Not a file but a pipe to the app that stores it.
            if (e.errno != OsConstants.EINVAL && e.errno != OsConstants.EROFS) throw e.rethrowAsIOException()
        }
    }

    /** The app that has the file is another one, and it can fail in any way. */
    private fun <T> reading(read: () -> T): T =
        try {
            read()
        } catch (e: Exception) {
            throw FileFailure(UNREADABLE, e)
        }

    private fun writing(write: () -> Unit) =
        try {
            write()
        } catch (e: IOException) {
            val full = (e.cause as? ErrnoException)?.errno in setOf(OsConstants.ENOSPC, OsConstants.EDQUOT)
            throw FileFailure(if (full) "USIR_ARCHIVE_STORAGE_FULL" else NOT_WRITTEN, e)
        }

    /** A failure with its code for Dart (`SystemErrorCodes`). */
    private class FileFailure(val code: String, cause: Exception? = null) : IOException(code, cause)

    private companion object {
        const val REQUEST = 0x0502
        const val PIECE = 1 shl 16
        const val NOT_WRITTEN = "USIR_APP_FILE_NOT_WRITTEN"
        const val UNREADABLE = "USIR_APP_FILE_UNREADABLE"

        /** How JPEG, PNG and GIF files begin. */
        val formats = listOf("\u00ff\u00d8\u00ff", "\u0089PNG", "GIF8")

        /** Each takes four bytes of memory while a picture is made into a JPEG file. */
        const val MOST_POINTS = 50_000_000
    }
}
