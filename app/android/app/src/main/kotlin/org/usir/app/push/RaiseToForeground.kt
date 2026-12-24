// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.app.Service
import android.content.Intent
import android.os.Binder
import android.os.IBinder

/**
 * A UnifiedPush distributor binds to this for some seconds before it delivers a push. The app
 * then counts as in the foreground, as the distributor does, and reaches the network while the
 * phone sleeps. It does nothing else, so it does not matter who binds to it.
 */
class RaiseToForeground : Service() {
    override fun onBind(intent: Intent): IBinder = Binder()
}
