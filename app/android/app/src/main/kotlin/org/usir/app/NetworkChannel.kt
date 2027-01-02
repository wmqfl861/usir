// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkAddress
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel
import java.io.File
import java.io.IOException
import java.math.BigInteger
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface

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
            if (network == this.network && kind == this.kind) return
            val isOfTheSameKind = kind == this.kind
            this.network = network
            this.kind = kind
            // First, or what the core library asks next goes the old way.
            val addresses = network?.let(connectivity::getLinkProperties)?.linkAddresses
            if (addresses != null) Connections.end(besides = addresses.map(LinkAddress::getAddress))
            main.post {
                if (watching !== this) return@post
                // It is in another Wi-Fi, or a VPN is on or off: nothing is connected any more.
                if (isOfTheSameKind) events.success("none")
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

/**
 * The app's TCP connections. Each stays with the address of the phone that it began with. Android
 * ends them when the phone loses this address, and that is late or never: in a Wi-Fi that can
 * hardly be reached any more they wait for their answers although the phone uses the mobile network
 * already, and they go on over the mobile network when there is Wi-Fi again, because most phones
 * keep both.
 */
private object Connections {
    private val open = File("/proc/self/fd")

    /**
     * Ends those that do not come from one of these addresses. Whoever uses one sees it end. What
     * goes to the app itself or to another phone in the same Wi-Fi stays, such as the move to a new
     * phone: it does not matter to them what network the phone uses for the rest.
     */
    fun end(besides: List<InetAddress>) {
        for (number in open.list().orEmpty()) {
            try {
                if (!Os.readlink("$open/$number").startsWith("socket:")) continue
                ParcelFileDescriptor.fromFd(number.toInt()).use {
                    // Only what is connected has one. The direct channels of private chats are not:
                    // they are UDP, and find another way themselves.
                    val to = Os.getpeername(it.fileDescriptor) as? InetSocketAddress ?: return@use
                    val from = Os.getsockname(it.fileDescriptor) as? InetSocketAddress ?: return@use
                    if (from.address !in besides && !isNear(from.address, to.address)) {
                        Os.shutdown(it.fileDescriptor, OsConstants.SHUT_RDWR)
                    }
                }
            } catch (_: ErrnoException) {
                // It is not connected to anything, or has just been closed.
            } catch (_: IOException) {
                // The same.
            }
        }
    }

    /** Whether the phone still has its address, and the other one is in the same local network. */
    private fun isNear(
        own: InetAddress,
        other: InetAddress,
    ): Boolean {
        val addresses = NetworkInterface.getByInetAddress(own)?.interfaceAddresses.orEmpty()
        val prefix = addresses.find { it.address == own }?.networkPrefixLength ?: return false
        val difference = BigInteger(1, own.address).xor(BigInteger(1, other.address))
        return difference.bitLength() <= own.address.size * 8 - prefix
    }
}
