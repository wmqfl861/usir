// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.app.Service
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import androidx.browser.auth.AuthTabIntent

/**
 * A browser with Auth Tabs in debug builds, as the browsers of older emulators have none. It is
 * one of the phone's only once `tests/e2e/wp9/android_system.sh` has turned it on. The path of the
 * page says what becomes of the login there.
 */
class BrowserStandIn : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent.getBooleanExtra(AuthTabIntent.EXTRA_LAUNCH_AUTH_TAB, false)) {
            when (intent.data?.path) {
                "/done" -> setResult(AuthTabIntent.RESULT_OK, Intent().setData(answer()))
                "/not-ours" -> setResult(AuthTabIntent.RESULT_VERIFICATION_FAILED)
            }
        } else {
            // As the website's page does it.
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("usir://oidc#state=tab")))
        }
        finish()
    }

    private fun answer(): Uri {
        val host = intent.getStringExtra(AuthTabIntent.EXTRA_HTTPS_REDIRECT_HOST)
        val path = intent.getStringExtra(AuthTabIntent.EXTRA_HTTPS_REDIRECT_PATH)
        return Uri.parse("https://$host$path#state=auth-tab")
    }

    /** What it is that makes others know of its Auth Tabs. */
    class AuthTabs : Service() {
        override fun onBind(intent: Intent?) = null
    }

    /**
     * Turns it on, or off without the extra "on". The app goes on running, which it would not if
     * the shell did it.
     */
    class Switch : BroadcastReceiver() {
        override fun onReceive(
            context: Context,
            intent: Intent,
        ) {
            val state =
                if (intent.getBooleanExtra("on", false)) {
                    PackageManager.COMPONENT_ENABLED_STATE_ENABLED
                } else {
                    PackageManager.COMPONENT_ENABLED_STATE_DEFAULT
                }
            for (part in listOf(BrowserStandIn::class.java, AuthTabs::class.java)) {
                context.packageManager.setComponentEnabledSetting(
                    ComponentName(context, part),
                    state,
                    PackageManager.DONT_KILL_APP,
                )
            }
        }
    }
}
