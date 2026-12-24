// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.content.Context
import android.content.SharedPreferences

/**
 * A way for this phone to hear of new messages, with the name that Dart has for it. The app takes
 * the first that works (docs/adr/0027-push-on-android.md) unless the user has chosen one.
 */
internal enum class NoticeWay(
    val label: String,
) {
    GOOGLE("google") {
        override fun isHere(context: Context) = GooglePush.isHere(context)
    },
    UNIFIED_PUSH("unifiedPush") {
        override fun isHere(context: Context) = UnifiedPush.distributors(context).isNotEmpty()
    },

    /** [ConnectionService]. The app never takes it by itself: it shows a notification all the time. */
    OWN_CONNECTION("ownConnection") {
        override fun isHere(context: Context) = true
    }, ;

    /** Whether the phone has what it needs. */
    abstract fun isHere(context: Context): Boolean

    companion object {
        /** What the user has chosen; null leaves it to the app. */
        fun chosen(context: Context): NoticeWay? {
            val label = kept(context).getString("chosen", null)
            return entries.firstOrNull { it.label == label }
        }

        /** The user wants the one with this name; null leaves it to the app again. */
        fun choose(
            context: Context,
            label: String?,
        ) = kept(context).edit().putString("chosen", label).apply()

        private fun kept(context: Context): SharedPreferences =
            context.getSharedPreferences("notice_way", Context.MODE_PRIVATE)
    }
}
