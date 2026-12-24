// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import io.flutter.plugin.common.MethodChannel

/**
 * Nothing: Google's dialog is closed source, and the user logs in on Google's page in the browser.
 * See the class of the same name in src/store.
 */
@Suppress("UNUSED_PARAMETER")
internal class GoogleLogin(activity: Activity) {
    fun show(
        clientId: String,
        nonce: String,
        reply: MethodChannel.Result,
    ) = reply.success("none")
}
