// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.SystemClock
import android.util.Log
import org.usir.core.CoreLibrary
import org.usir.core.Notice
import org.usir.core.Notices
import org.usir.core.Signal
import java.io.File
import java.util.concurrent.Executors

/** For logs: they say neither which room or message a push is about nor where the phone is reached. */
internal const val TAG = "usir-push"

/**
 * What happens when the phone hears of a message. The app gets it while it is in front; otherwise
 * the core library reads the message, without Flutter, and a notification says what it may.
 */
internal object Arrival {
    /** Android gives the receiver of a push ten seconds, also when it has to wait for others. */
    private const val READ_WITHIN_MS = 8_000L

    /** One after the other: together they would need the memory of all. */
    private val queue = Executors.newSingleThreadExecutor()

    /** Takes [push], the encrypted body, and ends [receiver] when it is done with it. */
    fun take(
        context: Context,
        push: ByteArray,
        receiver: BroadcastReceiver.PendingResult,
    ) {
        val at = System.currentTimeMillis()
        val until = SystemClock.elapsedRealtime() + READ_WITHIN_MS
        queue.execute {
            try {
                val signal = Notices.signal(context, push)
                if (signal != null) {
                    tell(context, signal, at, until - SystemClock.elapsedRealtime())
                } else {
                    // From before the last login, or not from the push gateway.
                    Log.i(TAG, "not for this account")
                }
            } finally {
                receiver.finish()
            }
        }
    }

    /** Takes what the app's own connection has brought, and returns when it is done with it. */
    fun take(
        context: Context,
        signal: Signal,
    ) {
        val at = System.currentTimeMillis()
        queue.submit { tell(context, signal, at, READ_WITHIN_MS) }.get()
    }

    private fun tell(
        context: Context,
        signal: Signal,
        at: Long,
        leftMs: Long,
    ) {
        noteForTest(context, signal, at)
        if (PushChannel.handToApp(signal)) return
        val notice = read(context, signal, leftMs)
        // The user may have opened the app by now.
        if (notice.isNews && !PushChannel.handToApp(signal)) MessageNotice.show(context, signal.room, notice)
    }

    /** Shows the notification for a message that the app, which is in front, leaves to it. */
    fun show(
        context: Context,
        signal: Signal,
    ) = queue.execute {
        val notice = read(context, signal, READ_WITHIN_MS)
        if (notice.isNews) MessageNotice.show(context, signal.room, notice)
    }

    private fun read(
        context: Context,
        signal: Signal,
        leftMs: Long,
    ): Notice {
        val notice = Notices.read(context, signal.room, signal.event, leftMs.coerceAtLeast(0).toInt())
        Log.i(TAG, "a message: ${notice.outcome}")
        return notice
    }

    /**
     * Writes down that the phone has heard of a message [at] this time, while the measuring app has
     * a test of that going (`DiagnosticsApi.startNoticeTest`). Only that app makes the file.
     */
    private fun noteForTest(
        context: Context,
        signal: Signal,
        at: Long,
    ) {
        val arrived = File(CoreLibrary.dataDirectory(context), "test_account/arrived")
        if (arrived.exists()) arrived.appendText("${signal.event} $at\n")
    }
}

/** Google Play services deliver here ([GooglePush]). */
class GooglePushReceiver : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        val push = intent.getByteArrayExtra("rawData") ?: return
        Arrival.take(context.applicationContext, push, goAsync())
    }
}

/** The distributor answers and delivers here ([UnifiedPush]). */
class UnifiedPushReceiver : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        // Any app can send this. Only the distributor knows the token, and only who knows the
        // account's registration can make a push that opens.
        val token = UnifiedPush.token(context) ?: return
        if (intent.getStringExtra("token") != token) return
        intent.getStringExtra("id")?.let { UnifiedPush.acknowledge(context, it) }
        when (intent.action) {
            "$CONNECTOR.MESSAGE" -> {
                val push = intent.getByteArrayExtra("bytesMessage") ?: return
                Arrival.take(context.applicationContext, push, goAsync())
            }
            "$CONNECTOR.NEW_ENDPOINT" ->
                intent.getStringExtra("endpoint")?.let { PushChannel.tellApp("address", "address" to it) }
            "$CONNECTOR.UNREGISTERED" -> {
                UnifiedPush.forget(context)
                PushChannel.tellApp("withdrawn")
            }
            "$CONNECTOR.REGISTRATION_FAILED" -> {
                val reason = intent.getStringExtra("reason")?.takeIf(Regex("[A-Z_]{1,50}")::matches)
                Log.w(TAG, "the distributor gives out no address: ${reason ?: "no reason"}")
                PushChannel.tellApp("none")
            }
        }
    }

    private companion object {
        const val CONNECTOR = "org.unifiedpush.android.connector"
    }
}
