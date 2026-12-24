// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import org.usir.app.push.Arrival
import org.usir.app.push.ConnectionService
import org.usir.core.CoreLibrary
import kotlin.concurrent.thread

/**
 * Takes the place of the push services, and of a login, in debug builds. A broadcast that names a
 * message has a push about it arrive, encrypted for this phone. One that names a homeserver logs
 * somebody in there, who has a chat and a channel, and turns on the app's own connection
 * (`tests/e2e/wp9/android_notice.sh`).
 */
class PushStandIn : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        val pending = goAsync()
        thread {
            CoreLibrary.load(context)
            val server = intent.getStringExtra("server")
            if (server != null) {
                val data = CoreLibrary.dataDirectory(context).path
                val token = intent.getStringExtra("token")!!
                check(logIn(data, server, token, showsAll = intent.getBooleanExtra("shows_all", false)))
                ConnectionService.start(context.applicationContext)
                pending.finish()
            } else {
                val push = seal(intent.getStringExtra("room_id")!!, intent.getStringExtra("event_id")!!)!!
                Arrival.take(context.applicationContext, push, pending)
            }
        }
    }

    private companion object {
        /** `core/usir-notify/src/android.rs`, only in debug builds, like [seal]. */
        @JvmStatic
        external fun logIn(
            dataDirectory: String,
            server: String,
            token: String,
            showsAll: Boolean,
        ): Boolean

        @JvmStatic
        external fun seal(
            room: String,
            event: String,
        ): ByteArray?
    }
}
