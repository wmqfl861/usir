// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.system.ErrnoException
import android.system.OsConstants
import io.flutter.plugin.common.MethodChannel
import java.io.IOException
import kotlin.concurrent.thread

/** What went wrong with a file, with its code for Dart (`SystemErrorCodes`). */
internal class FileFailure(val code: String, cause: Exception? = null) : IOException(code, cause) {
    companion object {
        const val NOT_WRITTEN = "USIR_APP_FILE_NOT_WRITTEN"
        const val UNREADABLE = "USIR_APP_FILE_UNREADABLE"
    }
}

/** The app that has the file can be another one, and it can fail in any way. */
internal fun <T> reading(read: () -> T): T =
    try {
        read()
    } catch (e: Exception) {
        throw FileFailure(FileFailure.UNREADABLE, e)
    }

internal fun <T> writing(write: () -> T): T =
    try {
        write()
    } catch (e: IOException) {
        val full = (e.cause as? ErrnoException)?.errno in setOf(OsConstants.ENOSPC, OsConstants.EDQUOT)
        throw FileFailure(if (full) "USIR_ARCHIVE_STORAGE_FULL" else FileFailure.NOT_WRITTEN, e)
    }

/** Answers Dart with what [work] with files gives, which has a thread of its own. */
internal fun MethodChannel.Result.answer(activity: Activity, work: () -> Any?) {
    thread {
        val outcome = runCatching(work)
        activity.runOnUiThread {
            outcome.fold(::success) {
                val code = (it as? FileFailure)?.code ?: FileFailure.NOT_WRITTEN
                // What it says can have the name of the file.
                error(code, (it.cause ?: it).javaClass.name, null)
            }
        }
    }
}
