// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel

/**
 * Which network the phone uses, now and whenever that changes; the Dart half is
 * app/lib/platform/network.dart, and the names are those of `NetworkKind`.
 */
internal class NetworkChannel(context: Context, messenger: BinaryMessenger) : EventChannel.StreamHandler {
    private val connectivity = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    private val main = Handler(Looper.getMainLooper())
    private var watching: Watching? = null

    init {
        EventChannel(messenger, "org.usir.app/network").setStreamHandler(this)
    }

    override fun onListen(
        arguments: Any?,
        events: EventChannel.EventSink,
    ) {
        onCancel(null)
        try {
            watching = Watching(events).also(connectivity::registerDefaultNetworkCallback)
        } catch (e: SecurityException) {
            // Android 11 can take this app for the system itself, by a mistake of its own, and then
            // tells it nothing until it is started anew (https://issuetracker.google.com/issues/175055271).
            events.success("unknown")
        }
    }

    override fun onCancel(arguments: Any?) {
        watching?.let(connectivity::unregisterNetworkCallback)
        watching = null
    }

    /** Android calls it in a thread of its own. */
    private inner class Watching(
        private val events: EventChannel.EventSink,
    ) : ConnectivityManager.NetworkCallback() {
        private var network = connectivity.activeNetwork
        private var kind = kindOf(connectivity.getNetworkCapabilities(network))

        init {
            events.success(kind)
        }

        override fun onCapabilitiesChanged(
            network: Network,
            networkCapabilities: NetworkCapabilities,
        ) = tell(network, kindOf(networkCapabilities))

        override fun onLost(network: Network) = tell(null, "none")

        /** Not all of it matters here: Android also tells every change of the signal. */
        private fun tell(
            network: Network?,
            kind: String,
        ) {
            main.post {
                if (watching !== this || network == this.network && kind == this.kind) return@post
                // It is in another Wi-Fi, or a VPN is on or off: nothing is connected any more.
                if (kind == this.kind) events.success("none")
                this.network = network
                this.kind = kind
                events.success(kind)
            }
        }
    }

    private fun kindOf(capabilities: NetworkCapabilities?): String {
        val uses = { transport: Int -> capabilities?.hasTransport(transport) == true }
        return when {
            capabilities == null -> "none"
            uses(NetworkCapabilities.TRANSPORT_WIFI) || uses(NetworkCapabilities.TRANSPORT_ETHERNET) -> "wifi"
            // A VPN has the transport below it as well.
            uses(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cellular"
            else -> "unknown"
        }
    }
}
