// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.core

import android.content.Context

/**
 * A connection to the homeserver of whoever is logged in, for a phone that no push service reaches.
 * The core library decides when to ask the server and when the phone may sleep
 * (`core/usir-notify/src/connection.rs`), and [phone] does it.
 *
 * All but [stay] return at once, and any thread can call them.
 */
class Connection(
    private val context: Context,
    private val phone: Phone,
) {
    /** What the core library needs of the phone. It asks for one thing after the other. */
    interface Phone {
        /**
         * Keeps the phone awake until [maySleep], and turns off the alarm. No single step takes
         * longer than a minute.
         */
        fun stayAwake()

        /**
         * Lets the phone sleep until the network has something for the app, or until the alarm in
         * [alarmMs], if that is not 0. That one goes to [alarm].
         */
        fun maySleep(alarmMs: Long)

        /** Tells the user of a message before it returns. */
        fun arrived(
            room: String,
            event: String,
        )

        /** Keeps [mark] for the next [stay], in place of the one before. */
        fun remember(mark: String)
    }

    /** Why [stay] has ended. */
    enum class End { CLOSED, SIGNED_OUT, FAILED }

    private val number: Int

    init {
        CoreLibrary.load(context)
        number = open()
    }

    /**
     * Stays connected until [close], and goes on from [mark] if there is one. Blocks the calling
     * thread.
     *
     * [End.SIGNED_OUT] means that nobody is logged in any more. [End.FAILED] is worth another try
     * later: just after its start the phone may not be ready.
     */
    fun stay(mark: String?): End =
        when (stay(number, CoreLibrary.dataDirectory(context).path, mark, phone)) {
            "stopped" -> End.CLOSED
            "signed_out" -> End.SIGNED_OUT
            else -> End.FAILED
        }

    /** The phone uses another network from now on, or none. */
    fun network(isThere: Boolean) = network(number, isThere)

    /** The alarm has gone off. */
    fun alarm() = alarm(number)

    /** The user has left the app. */
    fun left() = left(number)

    /** Ends [stay], for good. */
    fun close() = close(number)

    /** `core/usir-notify/src/android/connection.rs`, like the others. */
    private companion object {
        @JvmStatic
        external fun open(): Int

        @JvmStatic
        external fun stay(
            number: Int,
            dataDirectory: String,
            mark: String?,
            phone: Phone,
        ): String

        @JvmStatic
        external fun network(
            number: Int,
            isThere: Boolean,
        )

        @JvmStatic
        external fun alarm(number: Int)

        @JvmStatic
        external fun left(number: Int)

        @JvmStatic
        external fun close(number: Int)
    }
}
