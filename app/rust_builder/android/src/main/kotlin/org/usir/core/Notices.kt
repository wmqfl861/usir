// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.core

import android.content.Context
import org.json.JSONObject

/** What the notification for a push says. */
data class Notice(
    /** How far reading the message got, for logs: it says nothing about the message. */
    val outcome: String,
)

/**
 * Reads the message that a push names. The core library does it
 * (`core/usir-notify`), without Flutter and whether or not the app is open.
 */
object Notices {
    /** Blocks the calling thread for [limitMs] at most. */
    fun read(
        context: Context,
        room: String,
        event: String,
        limitMs: Int,
    ): Notice {
        CoreLibrary.load(context)
        val answer = ask(CoreLibrary.dataDirectory(context).path, room, event, limitMs)
        return Notice(JSONObject(answer).getString("outcome"))
    }

    /** `core/usir-notify/src/android.rs`. */
    @JvmStatic
    private external fun ask(
        dataDirectory: String,
        room: String,
        event: String,
        limitMs: Int,
    ): String
}
