// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.SharedPreferences
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.RemoteException
import android.util.Log
import java.util.UUID
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

/**
 * Web pushes from Google's push service, on phones that have Google Play services.
 *
 * It is what browsers do: the services give out an address that takes pushes from the holder of
 * one VAPID key only. That needs no library of Google's and no Firebase project
 * (docs/adr/0027-push-on-android.md). What arrives goes to [GooglePushReceiver].
 */
internal object GooglePush {
    private const val SERVICES = "com.google.android.gms"
    private const val ANSWER_WITHIN_S = 30L
    private val token = Regex("[A-Za-z0-9_-]+:[A-Za-z0-9_-]{20,500}")
    private val errorCode = Regex("[A-Z_]{1,50}")

    /** What the services listen to. */
    private val service = Intent("com.google.android.c2dm.intent.REGISTER").setPackage(SERVICES)

    /** Whether this phone has the services. */
    fun isHere(context: Context): Boolean = context.packageManager.resolveService(service, 0) != null

    /**
     * The address of this phone, the same as before if it still holds; null when the services are
     * not there or do not give one out. Blocks for up to two minutes.
     */
    fun register(
        context: Context,
        vapidKey: String,
    ): String? {
        val kept = kept(context)
        // An address is bound to one VAPID key.
        if (kept.getString("vapid", null) != vapidKey) unregister(context)
        // Google does not bring back a registration that was given up: it hands out an address
        // that takes nothing. So each has a name of its own.
        val name = kept.getString("name", null) ?: "wp:${UUID.randomUUID()}"
        kept
            .edit()
            .putString("name", name)
            .putString("vapid", vapidKey)
            .apply()
        // Just after the phone has started the services refuse at first.
        for (pause in longArrayOf(0, 2, 10)) {
            TimeUnit.SECONDS.sleep(pause)
            val answer = ask(context, question(vapidKey, name)) ?: return null
            // The services put the name in front of it.
            val given = answer.getString("registration_id")?.removePrefix("$name:")
            if (given != null && token.matches(given)) return "https://fcm.googleapis.com/fcm/send/$given"
            val error = answer.getString("error")?.takeIf(errorCode::matches)
            Log.w(TAG, "Google gives out no address: ${error ?: "no reason"}")
        }
        return null
    }

    /** Gives the address up, if there is one. Blocks for a moment. */
    fun unregister(context: Context) {
        val kept = kept(context)
        val name = kept.getString("name", null) ?: return
        ask(context, question(kept.getString("vapid", null)!!, name).apply { putString("delete", "1") })
        // Even if Google has not heard of it, nobody is told that address any more.
        kept.edit().clear().apply()
    }

    private fun kept(context: Context): SharedPreferences =
        context.getSharedPreferences("google_push", Context.MODE_PRIVATE)

    /** About the registration with this name. */
    private fun question(
        vapidKey: String,
        name: String,
    ) = Bundle().apply {
        putString("scope", "GCM")
        putString("sender", vapidKey)
        putString("subscription", vapidKey)
        putString("X-subscription", vapidKey)
        putString("subtype", name)
        putString("X-subtype", name)
    }

    /** What the services answer; null when they are not there or say nothing. */
    private fun ask(
        context: Context,
        question: Bundle,
    ): Bundle? {
        val answer = CompletableFuture<Bundle?>()
        val answerTo =
            Messenger(
                Handler(Looper.getMainLooper()) {
                    answer.complete(it.data.getBundle("data"))
                    true
                },
            )
        val connection =
            object : ServiceConnection {
                override fun onServiceConnected(
                    name: ComponentName,
                    binder: IBinder,
                ) {
                    try {
                        Messenger(binder).send(message(context, question, answerTo))
                    } catch (_: RemoteException) {
                        answer.complete(null)
                    }
                }

                override fun onServiceDisconnected(name: ComponentName) {
                    answer.complete(null)
                }
            }
        return try {
            if (!context.bindService(service, connection, Context.BIND_AUTO_CREATE)) return null
            answer.get(ANSWER_WITHIN_S, TimeUnit.SECONDS)
        } catch (_: SecurityException) {
            null
        } catch (_: TimeoutException) {
            null
        } finally {
            // Also after bindService() has said no.
            context.unbindService(connection)
        }
    }

    private fun message(
        context: Context,
        question: Bundle,
        answerTo: Messenger,
    ): Message =
        Message.obtain().apply {
            what = 1
            arg1 = 1
            replyTo = answerTo
            data =
                Bundle().apply {
                    putBoolean("oneWay", false)
                    putString("pkg", context.packageName)
                    putBundle("data", question)
                }
        }
}
