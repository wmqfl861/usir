// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.usir.app.MainActivity
import org.usir.app.R
import org.usir.core.Notice
import java.util.Locale

/**
 * The notifications that say that there are new messages, one for each conversation, and another
 * one for those in it that mention the user.
 */
internal object MessageNotice {
    private const val CHANNEL = "messages"
    private const val NEW_MESSAGE = 1
    private const val MENTION = 3

    /** What the address of an intent begins with that names a room. */
    private const val ROOM = "room"

    /** Stands for the room of the notification that [tryNumber] shows. */
    private const val TRIAL = "trial"

    /**
     * Shows what [notice] says of a message in [room], in place of what was there about the same
     * conversation. A tap opens that. A message that mentions the user takes only the place of
     * another one that does.
     */
    fun show(
        context: Context,
        room: String,
        notice: Notice,
    ) {
        createChannel(context)
        val words = inLanguage(context, notice.language)
        val says = says(words, notice)
        val general = builder(context).setContentTitle(words.getString(R.string.notice_new_message))
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        val shown =
            builder(context)
                .setContentTitle(notice.title ?: says)
                .setSubText(notice.community)
                // Where the user hides on the lock screen what is private.
                .setPublicVersion(general.build())
                // Most home screens add these up on the app's icon.
                .setNumber(notice.number)
                .setDefaults(NotificationCompat.DEFAULT_ALL)
                .setContentIntent(PendingIntent.getActivity(context, NEW_MESSAGE, tap(context, room), flags))
                .setAutoCancel(true)
        if (notice.title != null) {
            shown.setContentText(says).setStyle(NotificationCompat.BigTextStyle().bigText(says))
        }
        // The system drops it if the user does not want any.
        notifications(context).notify(room, if (notice.mentionsMe) MENTION else NEW_MESSAGE, shown.build())
        notice.badge?.let { Badge.set(context, it) }
    }

    /**
     * For the measuring app, whose user looks at what the home screen makes of it: a notification
     * that stands for [number] messages, and the same on the icon. With 0 both are gone.
     */
    fun tryNumber(
        context: Context,
        number: Int,
    ) {
        if (number > 0) {
            createChannel(context)
            val words = context.getString(R.string.notice_new_message)
            val shown = builder(context).setContentTitle(words).setNumber(number)
            notifications(context).notify(TRIAL, NEW_MESSAGE, shown.build())
        } else {
            notifications(context).cancel(TRIAL, NEW_MESSAGE)
        }
        Badge.set(context, number)
    }

    /** The room that each of them is about, by what [remove] knows it by. */
    fun rooms(context: Context): Map<String, String> = shown(context).associate { key(it) to it.tag }

    /** Takes away [notices]. One that has come in the place of one of them since stays. */
    fun remove(
        context: Context,
        notices: List<String>,
    ) {
        for (notice in shown(context)) {
            if (key(notice) in notices) notifications(context).cancel(notice.tag, notice.id)
        }
    }

    private fun shown(context: Context): List<StatusBarNotification> =
        notifications(context).activeNotifications.filter { it.id == NEW_MESSAGE || it.id == MENTION }

    private fun key(notice: StatusBarNotification): String = "${notice.postTime} ${notice.key}"

    /** The room of the notification that the user has tapped, if [intent] comes from one. */
    fun tappedRoom(intent: Intent): String? {
        // Someone who comes back through the list of recent apps has not tapped it again.
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
        return intent.data?.takeIf { it.scheme == ROOM }?.schemeSpecificPart
    }

    /** What [notice] says of the message itself, in the language of [words]. */
    private fun says(
        words: Context,
        notice: Notice,
    ): String {
        val what =
            when (notice.kind) {
                "nudge" -> words.getString(R.string.notice_nudge)
                "text" -> notice.text
                "image" -> words.getString(R.string.notice_image)
                "voice" -> words.getString(R.string.notice_voice)
                "video" -> words.getString(R.string.notice_video)
                "file" -> words.getString(R.string.notice_file, notice.text.orEmpty()).trim()
                else -> null
            } ?: words.getString(R.string.notice_new_message)
        val who =
            when {
                !notice.mentionsMe -> notice.sender ?: return what
                notice.sender == null -> words.getString(R.string.notice_mention)
                else -> words.getString(R.string.notice_mention_by, notice.sender)
            }
        // More than that there is a message says the mention itself.
        return if (notice.kind == "message" && notice.mentionsMe) who else words.getString(R.string.notice_from, who, what)
    }

    /** Has the texts in [language], the user's choice for the app; without one, in the phone's. */
    private fun inLanguage(
        context: Context,
        language: String?,
    ): Context {
        if (language == null) return context
        val configuration = Configuration(context.resources.configuration)
        configuration.setLocale(Locale.forLanguageTag(language))
        return context.createConfigurationContext(configuration)
    }

    private fun builder(context: Context): NotificationCompat.Builder =
        NotificationCompat
            .Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.notice)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            // Before Android 8, which has the channel for it.
            .setPriority(NotificationCompat.PRIORITY_HIGH)

    private fun createChannel(context: Context) =
        NotificationManagerCompat.from(context).createNotificationChannel(
            NotificationChannelCompat
                .Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_HIGH)
                .setName(context.getString(R.string.notice_channel_messages))
                .build(),
        )

    /** Opens the conversation in [room]. For another room it is another one to the system. */
    private fun tap(
        context: Context,
        room: String,
    ): Intent =
        Intent(context, MainActivity::class.java)
            .setData(Uri.fromParts(ROOM, room, null))
            .addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_CLEAR_TOP or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP,
            )

    private fun notifications(context: Context): NotificationManager =
        context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
}
