// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle

/**
 * A secret on its way to the user's password manager, over the clipboard.
 *
 * Android leaves it there until something else is copied, from 13 on for an hour, and some apps
 * read what is there each time the user opens them. So it goes when the user comes back from
 * another app, or some minutes later in this one.
 *
 * From Android 10 on an app may look at the clipboard only while the user has it in front. That is
 * enough: what they have copied in the meantime is not to go.
 */
internal class SecretClip(activity: Activity) {
    private val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    private val main = Handler(Looper.getMainLooper())
    private val late = Runnable {
        isDue = true
        take()
    }

    private var isThere = false
    private var isDue = false

    fun put(text: String) {
        val clip = ClipData.newPlainText("", text)
        clip.description.extras =
            PersistableBundle().apply {
                // ClipDescription.EXTRA_IS_SENSITIVE of Android 13, which the keyboards and the
                // systems of some makers knew before.
                putBoolean("android.content.extra.IS_SENSITIVE", true)
                putBoolean(OURS, true)
            }
        clipboard.setPrimaryClip(clip)
        isThere = true
        isDue = false
        main.removeCallbacks(late)
        main.postDelayed(late, KEPT_MS)
    }

    /** The user has gone elsewhere. */
    fun onStop() {
        isDue = true
    }

    fun onWindowFocusChanged(hasFocus: Boolean) {
        if (hasFocus) take()
    }

    private fun take() {
        if (!isThere || !isDue) return
        // None when nothing is there, and when the app may not look.
        val description = clipboard.primaryClipDescription ?: return
        isThere = false
        if (description.extras?.getBoolean(OURS) != true) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            clipboard.clearPrimaryClip()
        } else {
            clipboard.setPrimaryClip(ClipData.newPlainText("", ""))
        }
    }

    private companion object {
        /** Tells the secret from what the user copies. */
        const val OURS = "org.usir.app.secret"

        /** As on the iPhone (SystemChannel.swift). */
        const val KEPT_MS = 5 * 60 * 1000L
    }
}
