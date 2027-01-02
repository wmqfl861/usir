// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.app.BroadcastOptions
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.net.Uri
import android.os.Build
import java.util.UUID

/**
 * Web pushes by way of a UnifiedPush distributor: an app of the user's choice that stays
 * connected to its push service for all the others
 * (https://unifiedpush.org/developers/spec/android/, version AND_3). It answers, and delivers,
 * to [UnifiedPushReceiver].
 */
internal object UnifiedPush {
    private const val DISTRIBUTOR = "org.unifiedpush.android.distributor"

    /** The distributors on this phone, by package. */
    fun distributors(context: Context): List<String> =
        context.packageManager
            .queryBroadcastReceivers(Intent("$DISTRIBUTOR.REGISTER"), 0)
            .map { it.activityInfo.packageName }
            .distinct()

    /**
     * Asks a distributor for the address of this phone. Whether there is one to ask. Blocks while
     * the distributor has the screen, if it has not had it for this registration.
     */
    fun register(
        context: Context,
        vapidKey: String,
    ): Boolean {
        val here = distributors(context)
        val kept = kept(context)
        val before = kept.getString("distributor", null)
        val refused = kept.getStringSet("refused", null).orEmpty()
        val distributor =
            before?.takeIf(here::contains) ?: here.firstOrNull { it !in refused } ?: here.firstOrNull() ?: return false
        // The same token gets the same address again; an address is bound to one VAPID key.
        val token =
            token(context)?.takeIf { distributor == before && vapidKey == kept.getString("vapid", null) }
                ?: UUID.randomUUID().toString()
        kept
            .edit()
            .putString("distributor", distributor)
            .putString("token", token)
            .putString("vapid", vapidKey)
            .apply()
        if (kept.getString("visited", null) != distributor && PushChannel.visit(page(distributor))) {
            kept.edit().putString("visited", distributor).apply()
        }
        val name = context.applicationInfo.loadLabel(context.packageManager).toString()
        send(context, "REGISTER") {
            // It may have been stopped since the phone was started.
            addFlags(Intent.FLAG_INCLUDE_STOPPED_PACKAGES)
            putExtra("vapid", vapidKey)
            putExtra("message", name)
        }
        return true
    }

    /**
     * The page that a distributor has for the apps that register with it. It shows nothing and goes
     * away at once. But the distributor has had the screen then, and without that Android does not let it
     * begin to stay connected in the background, from version 12 on: it gives out an address,
     * and delivers nothing until the user opens it.
     */
    private fun page(distributor: String) =
        Intent(Intent.ACTION_VIEW, Uri.parse("unifiedpush://link"))
            .setPackage(distributor)
            .addFlags(Intent.FLAG_ACTIVITY_NO_ANIMATION)

    /**
     * The gateway does not send to the push service of the distributor: gives its address up.
     * Whether there is another distributor to ask, which is then the next one. Once all have
     * been refused it begins with the first again: the user may have given it another service.
     */
    fun refuse(context: Context): Boolean {
        val kept = kept(context)
        val distributor = kept.getString("distributor", null) ?: return false
        val refused = kept.getStringSet("refused", null).orEmpty() + distributor
        unregister(context)
        if (distributors(context).all(refused::contains)) return false
        kept.edit().putStringSet("refused", refused).apply()
        return true
    }

    /** Gives the address up, if there is one. */
    fun unregister(context: Context) {
        if (token(context) == null) return
        send(context, "UNREGISTER") {}
        forget(context)
    }

    /** The distributor has ended the registration. */
    fun forget(context: Context) = kept(context).edit().clear().apply()

    /** Without this the distributor sends the message again. */
    fun acknowledge(
        context: Context,
        id: String,
    ) = send(context, "MESSAGE_ACK") { putExtra("id", id) }

    /** What the distributor names the registration by, if there is one. */
    fun token(context: Context): String? = kept(context).getString("token", null)

    private fun kept(context: Context): SharedPreferences =
        context.getSharedPreferences("unified_push", Context.MODE_PRIVATE)

    private fun send(
        context: Context,
        action: String,
        extras: Intent.() -> Unit,
    ) {
        val intent =
            Intent("$DISTRIBUTOR.$action")
                .setPackage(kept(context).getString("distributor", null) ?: return)
                .putExtra("token", token(context))
                .apply(extras)
        // Tells the distributor which app it is.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val options = BroadcastOptions.makeBasic().setShareIdentityEnabled(true)
            context.sendBroadcast(intent, null, options.toBundle())
        } else {
            val self = Intent(context, UnifiedPushReceiver::class.java)
            intent.putExtra("pi", PendingIntent.getBroadcast(context, 0, self, PendingIntent.FLAG_IMMUTABLE))
            context.sendBroadcast(intent)
        }
    }
}
