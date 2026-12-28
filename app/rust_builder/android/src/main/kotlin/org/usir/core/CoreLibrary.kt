// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.core

import android.content.Context
import java.io.File

/**
 * The core library, `libusir_ffi.so`, in this process.
 *
 * Dart opens the library by itself, but only Java code can hand it the
 * application context, without which it cannot check the certificate of a
 * server. So it is loaded here first: by [CoreLibraryPlugin] for the app, and
 * by native code that uses the library without Flutter.
 */
object CoreLibrary {
    private var loaded = false

    /** Loads the library and hands it the application context, once per process. */
    @Synchronized
    fun load(context: Context) {
        if (loaded) return
        System.loadLibrary("usir_ffi")
        setUp(context.applicationContext)
        loaded = true
    }

    /**
     * The directory of the library's data, which exists on return. Of the
     * app's directories this is the one that Android itself keeps out of every
     * backup; the manifest leaves out the others too.
     */
    fun dataDirectory(context: Context): File = File(context.noBackupFilesDir, "core").apply { mkdirs() }

    /**
     * Whether the phone's secure hardware keeps the key of the library's secrets, as the system
     * says. That can take the hardware a moment, so not on the main thread.
     */
    fun isKeyInHardware(context: Context): Boolean = SecretFiles.isKeyInHardware(context)

    /** `core/usir-platform/src/android.rs`. */
    @JvmStatic
    private external fun setUp(context: Context)
}
