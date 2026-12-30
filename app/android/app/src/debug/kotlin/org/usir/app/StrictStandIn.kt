// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.content.BroadcastReceiver
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.os.StrictMode
import java.io.File
import java.io.FileOutputStream

/**
 * Has Android write into its log, in debug builds, what the app leaves open or behind: files,
 * activities, receivers, connections to services. A provider, because those are there before all
 * else. `tests/e2e/wp9/android_system.sh` looks at the log.
 */
class StrictStandIn : ContentProvider() {
    override fun onCreate(): Boolean {
        // The last one is what Android has for every app: it ends when it hands on the path of a file.
        val policy = StrictMode.VmPolicy.Builder().detectAll().penaltyLog().penaltyDeathOnFileUriExposure()
        StrictMode.setVmPolicy(policy.build())
        return true
    }

    /** Leaves a file open, to see that Android says so, and has it clean up, which is when it does. */
    class Leak : BroadcastReceiver() {
        override fun onReceive(
            context: Context,
            intent: Intent,
        ) {
            leave(File(context.cacheDir, "left-open"))
            Runtime.getRuntime().gc()
        }

        private fun leave(file: File) = FileOutputStream(file).write(0)
    }

    override fun query(
        uri: Uri,
        projection: Array<String>?,
        selection: String?,
        arguments: Array<String>?,
        order: String?,
    ): Cursor? = null

    override fun getType(uri: Uri): String? = null

    override fun insert(
        uri: Uri,
        values: ContentValues?,
    ): Uri? = null

    override fun update(
        uri: Uri,
        values: ContentValues?,
        selection: String?,
        arguments: Array<String>?,
    ): Int = 0

    override fun delete(
        uri: Uri,
        selection: String?,
        arguments: Array<String>?,
    ): Int = 0
}
