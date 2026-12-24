// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.usir.app.MainActivity
import org.usir.app.R

/** The notification that says that there are new messages. */
internal object MessageNotice {
    private const val CHANNEL = "messages"
    private const val NEW_MESSAGE = 1
    private const val ROOM = "org.usir.app.NOTICE_ROOM"

    /** Shows it, in place of the one before. A tap opens the conversation in [room]. */
    fun show(
        context: Context,
        room: String,
    ) {
        val manager = NotificationManagerCompat.from(context)
        manager.createNotificationChannel(
            NotificationChannelCompat
                .Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_HIGH)
                .setName(context.getString(R.string.notice_channel_messages))
                .build(),
        )
        val tap =
            Intent(context, MainActivity::class.java)
                .putExtra(ROOM, room)
                .addFlags(
                    Intent.FLAG_ACTIVITY_NEW_TASK or
                        Intent.FLAG_ACTIVITY_CLEAR_TOP or
                        Intent.FLAG_ACTIVITY_SINGLE_TOP,
                )
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        val notice =
            NotificationCompat
                .Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.notice)
                .setContentTitle(context.getString(R.string.notice_new_message))
                .setCategory(NotificationCompat.CATEGORY_MESSAGE)
                // Before Android 8, which has the channel for it.
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setDefaults(NotificationCompat.DEFAULT_ALL)
                .setContentIntent(PendingIntent.getActivity(context, NEW_MESSAGE, tap, flags))
                .setAutoCancel(true)
                .build()
        // The system drops it if the user does not want any.
        notifications(context).notify(NEW_MESSAGE, notice)
    }

    /** Takes it away: the app is in front and shows what is new itself. */
    fun remove(context: Context) = notifications(context).cancel(NEW_MESSAGE)

    /** The room of the notification that the user has tapped, if [intent] comes from one. */
    fun tappedRoom(intent: Intent): String? {
        // Someone who comes back through the list of recent apps has not tapped it again.
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
        return intent.getStringExtra(ROOM)
    }

    private fun notifications(context: Context): NotificationManager =
        context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
}
