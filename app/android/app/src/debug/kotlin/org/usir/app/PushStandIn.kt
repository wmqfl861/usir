// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import org.usir.core.Notices
import kotlin.concurrent.thread

/**
 * Takes the place of a push in debug builds: reads the message that the
 * broadcast names and logs the outcome (`tests/e2e/wp9/android_notice.sh`).
 */
class PushStandIn : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        val room = intent.getStringExtra("room_id") ?: return
        val event = intent.getStringExtra("event_id") ?: return
        val pending = goAsync()
        thread {
            try {
                Log.i("usir-notice", Notices.read(context, room, event, LIMIT_MS).outcome)
            } finally {
                pending.finish()
            }
        }
    }

    private companion object {
        /** Android ends a receiver after about ten seconds. */
        const val LIMIT_MS = 8_000
    }
}
