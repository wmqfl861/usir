// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri

/** Opens [url]. Only web pages: other addresses would let whoever wrote them start any app. */
internal fun webPage(url: String): Intent? {
    val uri = Uri.parse(url).normalizeScheme()
    if (uri.scheme != "https" && uri.scheme != "http") return null
    return Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)
}

/** False when there is no app for [intent]. */
internal fun Activity.start(intent: Intent): Boolean =
    try {
        startActivity(intent)
        true
    } catch (_: ActivityNotFoundException) {
        false
    }
