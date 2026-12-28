// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.core

import android.content.Context
import org.json.JSONObject

/** What a push says: in which room which event has come. */
data class Signal(
    val room: String,
    val event: String,
)

/**
 * What the notification for a message says. The core library finds it out
 * (`core/usir-notify/src/notice.rs`): what it does not know, or what the user
 * does not want to see there, is null. All but [outcome] is private, so this
 * is no data class, which would show everything in a log.
 */
class Notice internal constructor(json: JSONObject) {
    /** How far reading the message got, for logs: it says nothing about the message. */
    val outcome: String = json.getString("outcome")

    /** Whether the user is to hear of the message at all. */
    val isNews: Boolean = json.getBoolean("is_news")

    /** The number of unread messages for the app's icon; null when it stays as it is. */
    val badge: Int? = if (json.has("badge")) json.getInt("badge") else null

    /** For how many of them the notification stands. */
    val number: Int = json.optInt("number")

    /** The language that the user has chosen for the app, as a tag; null follows the phone. */
    val language: String? = json.textOf("language")

    /** The name of the conversation. */
    val title: String? = json.textOf("title")

    /** The name of the community that it belongs to. */
    val community: String? = json.textOf("community")

    /** Who wrote the message, where [title] does not say it. */
    val sender: String? = json.textOf("sender")

    /** Whether the message mentions the user. */
    val mentionsMe: Boolean = json.getBoolean("mentions_me")

    /** What came: `message`, `nudge`, `text`, `image`, `voice`, `video` or `file`. */
    val kind: String = json.getString("kind")

    /** How a text begins, or the name of a file. */
    val text: String? = json.textOf("text")

    private fun JSONObject.textOf(name: String): String? = if (has(name)) getString(name) else null
}

/** What has come of [Notices.register]. */
enum class Registration {
    /** The server knows. */
    DONE,

    /** Nobody is logged in, or not any more. */
    SIGNED_OUT,

    /** The app itself has not registered this login yet: before that no push is to come. */
    NOT_WANTED,

    /** The push gateway does not send to that push service. The app tells the user once it is open. */
    REFUSED,

    /** Worth another try later. */
    FAILED,
}

/**
 * Reads the message that a push names, and has pushes come in the first place. The core library
 * does it (`core/usir-notify`), without Flutter and whether or not the app is open.
 */
object Notices {
    /**
     * Tells the server of the account that the phone's push service finds it at [address] now.
     * Blocks the calling thread for [limitMs] at most.
     */
    fun register(
        context: Context,
        address: String,
        limitMs: Int,
    ): Registration {
        CoreLibrary.load(context)
        return when (register(CoreLibrary.dataDirectory(context).path, address, limitMs)) {
            "done" -> Registration.DONE
            "signed_out" -> Registration.SIGNED_OUT
            "not_wanted" -> Registration.NOT_WANTED
            "refused" -> Registration.REFUSED
            else -> Registration.FAILED
        }
    }

    /**
     * Which message [push] is about, the body of a web push as it arrived; null
     * when it is not for the account on this phone. Waits a moment for the
     * phone's secure hardware.
     */
    fun signal(
        context: Context,
        push: ByteArray,
    ): Signal? {
        CoreLibrary.load(context)
        val signal = JSONObject(open(push) ?: return null)
        return Signal(signal.getString("room_id"), signal.getString("event_id"))
    }

    /** Blocks the calling thread for [limitMs] at most. */
    fun read(
        context: Context,
        room: String,
        event: String,
        limitMs: Int,
    ): Notice {
        CoreLibrary.load(context)
        val answer = ask(CoreLibrary.dataDirectory(context).path, room, event, limitMs)
        return Notice(JSONObject(answer))
    }

    /** `core/usir-notify/src/android.rs`, like the others. */
    @JvmStatic
    private external fun register(
        dataDirectory: String,
        address: String,
        limitMs: Int,
    ): String

    @JvmStatic
    private external fun open(push: ByteArray): String?

    @JvmStatic
    private external fun ask(
        dataDirectory: String,
        room: String,
        event: String,
        limitMs: Int,
    ): String
}
