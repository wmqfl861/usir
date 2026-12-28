// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Bundle
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel

/**
 * Takes the links to this app that the user opens somewhere else and hands them to the one
 * [MainActivity]. A link goes to an activity in the task of whoever opens it, and a second
 * MainActivity there would open a second core library on the same files.
 */
class LinkActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        linkIn(intent)?.let { startActivity(LinksChannel.intent(this, it)) }
        finish()
    }

    private fun linkIn(intent: Intent): String? {
        val link = intent.dataString ?: return null
        // The website hands over what a login service answers beside the link and not in it
        // (contracts/formats/links.md), where fewer browsers change it.
        val fragment = intent.getStringExtra("fragment")
        return if (link == "usir://oidc" && fragment != null) "$link#$fragment" else link
    }
}

/**
 * Hands the links that open the app to the shell, each once: `SystemServices.openedLinks` in
 * Dart. What comes before anybody listens waits.
 */
internal class LinksChannel(messenger: BinaryMessenger) : EventChannel.StreamHandler {
    private val waiting = ArrayDeque<String>()
    private var events: EventChannel.EventSink? = null

    init {
        EventChannel(messenger, "org.usir.app/links").setStreamHandler(this)
    }

    /** The link that [intent] of the [MainActivity] brings, if any. */
    fun open(intent: Intent) {
        // Someone who comes back through the list of recent apps does not open it again.
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        intent.getStringExtra(LINK)?.let(::open)
    }

    fun open(link: String) {
        waiting.add(link)
        send()
    }

    override fun onListen(
        arguments: Any?,
        events: EventChannel.EventSink,
    ) {
        this.events = events
        send()
    }

    override fun onCancel(arguments: Any?) {
        events = null
    }

    private fun send() {
        val events = events ?: return
        while (true) events.success(waiting.removeFirstOrNull() ?: return)
    }

    companion object {
        private const val LINK = "org.usir.app.LINK"

        /** Brings the app's [MainActivity] to the front, or starts it, with [link]. */
        fun intent(
            context: Context,
            link: String,
        ): Intent =
            Intent(context, MainActivity::class.java)
                .putExtra(LINK, link)
                // Closes what is open on top of it, such as the browser with the login page.
                .addFlags(
                    Intent.FLAG_ACTIVITY_NEW_TASK or
                        Intent.FLAG_ACTIVITY_CLEAR_TOP or
                        Intent.FLAG_ACTIVITY_SINGLE_TOP,
                )
    }
}
