// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import org.usir.app.push.Arrival
import org.usir.core.CoreLibrary
import kotlin.concurrent.thread

/**
 * Takes the place of the push services in debug builds: a broadcast that names a message has a
 * push about it arrive, encrypted for this phone (`tests/e2e/wp9/android_notice.sh`).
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
            CoreLibrary.load(context)
            Arrival.take(context.applicationContext, seal(room, event)!!, pending)
        }
    }

    private companion object {
        /** `core/usir-notify/src/android.rs`, only in debug builds. */
        @JvmStatic
        external fun seal(
            room: String,
            event: String,
        ): ByteArray?
    }
}
