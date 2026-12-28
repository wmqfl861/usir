// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import androidx.browser.auth.AuthTabIntent
import androidx.browser.customtabs.CustomTabsClient

/**
 * The page where the user logs in to a service, in their browser and over the app. Which way the
 * answer takes is in contracts/formats/links.md; it always comes through [links]. Says the names
 * of `LoginPage` in Dart.
 */
internal class LoginPage(private val activity: Activity, private val links: LinksChannel) {
    /** What is open in an Auth Tab. */
    private class Open(val url: String, val answer: (String) -> Unit)

    private var open: Open? = null

    /** Shows [url]. The answer is an address on [website]. */
    fun show(
        url: String,
        website: String,
        answer: (String) -> Unit,
    ) {
        if (open != null) return answer("closed")
        val browser = CustomTabsClient.getPackageName(activity, null)
        if (browser == null || !CustomTabsClient.isAuthTabSupported(activity, browser)) return answer(showTab(url))
        // The browser hands the answer to this app and to nobody else.
        val page = webPage(url)?.setPackage(browser) ?: return answer("noBrowser")
        page.putExtras(AuthTabIntent.Builder().build().intent)
        page.putExtra(AuthTabIntent.EXTRA_HTTPS_REDIRECT_HOST, website)
        page.putExtra(AuthTabIntent.EXTRA_HTTPS_REDIRECT_PATH, "/oidc")
        open = Open(url, answer)
        activity.startActivityForResult(page, REQUEST)
    }

    /** Whether it was the answer to this page. */
    fun onActivityResult(
        requestCode: Int,
        resultCode: Int,
        data: Intent?,
    ): Boolean {
        if (requestCode != REQUEST) return false
        // Nobody waits any more when the system has ended the app in the meantime. The link comes
        // all the same, as it does from a tab.
        val page = open
        open = null
        when (resultCode) {
            AuthTabIntent.RESULT_OK -> {
                data?.dataString?.let(links::open)
                page?.answer("opened")
            }
            // The browser could not make sure that the website belongs to this app, and keeps the
            // answer for itself. A tab does without that.
            AuthTabIntent.RESULT_VERIFICATION_FAILED,
            AuthTabIntent.RESULT_VERIFICATION_TIMED_OUT,
            -> page?.answer(showTab(page.url))
            else -> page?.answer("closed")
        }
        return true
    }

    /**
     * In a tab of the browser, which closes when the answer opens the app ([LinksChannel.intent]).
     * Browsers without such tabs open it as any other page.
     */
    private fun showTab(url: String): String {
        val page = webPage(url) ?: return "noBrowser"
        // What makes it such a tab is that this is there; there is no session to join.
        page.putExtras(Bundle().apply { putBinder("android.support.customtabs.extra.SESSION", null) })
        return if (activity.start(page)) "opened" else "noBrowser"
    }

    private companion object {
        const val REQUEST = 0x0504
    }
}
