// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.os.Bundle
import android.util.Log
import org.usir.app.push.Arrival
import org.usir.app.push.ConnectionService
import org.usir.app.push.NoticeWay
import org.usir.app.push.Registrar
import org.usir.core.CoreLibrary
import kotlin.concurrent.thread

/**
 * Takes the place of the push services, and of a login, in debug builds
 * (`tests/e2e/wp9/android_notice.sh`). What a broadcast to it does depends on its extras:
 *
 * - `room_id` and `event_id`: a push about this message arrives, encrypted for this phone.
 * - `server`, `token` and `shows_all`: somebody logs in at this homeserver, who has a chat and a
 *   channel.
 * - `address`: a UnifiedPush distributor finds the phone there from now on ([DistributorStandIn]).
 * - `withdraw`: no pushes are to come any more.
 * - `connect`: the user turns on the app's own connection.
 * - `connect_not`: the same, but it is over at once, for example because the login is.
 */
class PushStandIn : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        val app = context.applicationContext
        if (intent.getBooleanExtra("connect_not", false)) {
            // On this thread, so that the service cannot begin in between.
            ConnectionService.start(app)
            ConnectionService.stop(app)
            return
        }
        val room = intent.getStringExtra("room_id")
        val server = intent.getStringExtra("server")
        val address = intent.getStringExtra("address")
        val pending = goAsync()
        thread {
            CoreLibrary.load(app)
            when {
                room != null -> {
                    val push = seal(room, intent.getStringExtra("event_id")!!)!!
                    return@thread Arrival.take(app, push, pending)
                }
                server != null -> {
                    val data = CoreLibrary.dataDirectory(app).path
                    val token = intent.getStringExtra("token")!!
                    check(logIn(data, server, token, showsAll = intent.getBooleanExtra("shows_all", false)))
                }
                address != null -> DistributorStandIn.findsPhoneAt(app, address)
                intent.getBooleanExtra("withdraw", false) -> DistributorStandIn.withdraw(app)
                intent.getBooleanExtra("connect", false) -> {
                    NoticeWay.choose(app, NoticeWay.OWN_CONNECTION.label)
                    Registrar.register(app, vapidKey = "of the test")
                }
            }
            pending.finish()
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

/**
 * A UnifiedPush distributor in debug builds. The phone has it only once a test has said where it
 * finds the phone.
 */
class DistributorStandIn : BroadcastReceiver() {
    /** What a distributor opens for a moment when an app asks for it. */
    class Page : Activity() {
        override fun onCreate(savedInstanceState: Bundle?) {
            super.onCreate(savedInstanceState)
            hasHadTheScreen = true
            setResult(RESULT_OK)
            finish()
        }
    }

    /** The app registers. */
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        Log.i("usir-distributor", "the app registers, and has opened the page: $hasHadTheScreen")
        kept(context).edit().putString("token", intent.getStringExtra("token")).apply()
        answer(context)
    }

    internal companion object {
        private var hasHadTheScreen = false

        /** Tells the app of [address]. The first time, the user chooses UnifiedPush before that. */
        fun findsPhoneAt(
            context: Context,
            address: String,
        ) {
            kept(context).edit().putString("address", address).apply()
            if (kept(context).contains("token")) return answer(context)
            context.packageManager.setComponentEnabledSetting(
                ComponentName(context, DistributorStandIn::class.java),
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED,
                PackageManager.DONT_KILL_APP,
            )
            NoticeWay.choose(context, NoticeWay.UNIFIED_PUSH.label)
            Registrar.register(context, vapidKey = "of the test")
        }

        fun withdraw(context: Context) {
            Registrar.unregister(context)
            kept(context).edit().clear().apply()
        }

        private fun answer(context: Context) =
            context.sendBroadcast(
                Intent("org.unifiedpush.android.connector.NEW_ENDPOINT")
                    .setPackage(context.packageName)
                    .putExtra("token", kept(context).getString("token", null))
                    .putExtra("endpoint", kept(context).getString("address", null)),
            )

        private fun kept(context: Context): SharedPreferences =
            context.getSharedPreferences("distributor", Context.MODE_PRIVATE)
    }
}
