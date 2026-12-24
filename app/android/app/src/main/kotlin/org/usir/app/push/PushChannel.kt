// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.Manifest
import android.app.Activity
import android.app.NotificationManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import org.usir.core.Signal
import java.util.concurrent.Executors

/**
 * Tells Dart what the system says about pushes, and asks the system for what Dart wants; the
 * Dart half is app/lib/platform/push.dart. There is one while the app has a window.
 */
internal class PushChannel(private val activity: Activity, messenger: BinaryMessenger) :
    MethodChannel.MethodCallHandler, EventChannel.StreamHandler {
    private val context: Context = activity.applicationContext

    /** What Dart gets as soon as it listens. */
    private val waiting = ArrayDeque<Map<String, String>>()
    private var events: EventChannel.EventSink? = null
    private var allowing: MethodChannel.Result? = null

    /** Whether the user has the app in front of them. */
    private var inFront = false

    init {
        MethodChannel(messenger, "org.usir.app/push").setMethodCallHandler(this)
        EventChannel(messenger, "org.usir.app/push/events").setStreamHandler(this)
        current = this
    }

    /** The window goes away. */
    fun close() {
        if (current === this) current = null
        events = null
    }

    fun onResume() {
        inFront = true
    }

    fun onPause() {
        inFront = false
    }

    /** [intent] opens the app: if it comes from a notification, Dart goes to its conversation. */
    fun open(intent: Intent) {
        MessageNotice.tappedRoom(intent)?.let { tell("tapped", "room" to it) }
    }

    fun onRequestPermissionsResult(requestCode: Int) {
        if (requestCode != ALLOW) return
        allowing?.success(allowed())
        allowing = null
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "allowed" -> result.success(allowed())
            "allow" -> allow(result)
            "ways" -> result.success(ways())
            "choose" -> {
                NoticeWay.choose(context, call.arguments as String?)
                result.success(null)
            }
            "register" -> {
                register(call.arguments as String)
                result.success(null)
            }
            "unregister" -> {
                unregister()
                result.success(null)
            }
            "refuse" -> result.success(UnifiedPush.refuse(context))
            "answer" -> {
                val signal = Signal(call.argument<String>("room")!!, call.argument<String>("event")!!)
                if (call.argument<Boolean>("show")!!) Arrival.show(context, signal)
                result.success(null)
            }
            "badge" -> {
                Badge.set(context, (call.arguments as Number).toInt())
                result.success(null)
            }
            "shown" -> result.success(MessageNotice.rooms(context))
            "remove" -> {
                MessageNotice.remove(context, call.arguments<List<String>>()!!)
                result.success(null)
            }
            "worksAsleep" -> result.success(worksAsleep())
            "askToWorkAsleep" -> {
                askToWorkAsleep()
                result.success(null)
            }
            "openSettings" -> {
                openSettings()
                result.success(null)
            }
            "openMakersSettings" -> {
                if (Maker.ofThisPhone()?.openSettings(activity) != true) openAppSettings()
                result.success(null)
            }
            else -> result.notImplemented()
        }
    }

    override fun onListen(
        arguments: Any?,
        events: EventChannel.EventSink,
    ) {
        this.events = events
        while (true) events.success(waiting.removeFirstOrNull() ?: return)
    }

    override fun onCancel(arguments: Any?) {
        events = null
    }

    /** On the main thread, like everything here but what goes through [registrar]. */
    private fun tell(
        what: String,
        vararg more: Pair<String, String>,
    ) {
        val event = mapOf("what" to what, *more)
        events?.success(event) ?: waiting.add(event)
    }

    private fun allowed(): Boolean =
        (context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).areNotificationsEnabled()

    /** Before Android 13 notifications are allowed until the user turns them off in the settings. */
    private fun allow(result: MethodChannel.Result) {
        val asks =
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        if (!asks || allowing != null) {
            result.success(allowed())
            return
        }
        allowing = result
        activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), ALLOW)
    }

    /** Whether the phone's battery optimisation leaves the app alone. */
    private fun worksAsleep(): Boolean =
        (context.getSystemService(Context.POWER_SERVICE) as PowerManager)
            .isIgnoringBatteryOptimizations(context.packageName)

    private fun askToWorkAsleep() {
        val app = Uri.parse("package:${context.packageName}")
        try {
            activity.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, app))
        } catch (e: ActivityNotFoundException) {
            // Some makers leave out the question, but not the list where the user can change it.
            activity.startActivity(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
        }
    }

    /** Where the user allows the app to show notifications. */
    private fun openSettings() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return openAppSettings()
        activity.startActivity(
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
        )
    }

    /** All that the phone's settings have about the app: many makers put theirs there as well. */
    private fun openAppSettings() =
        activity.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}")),
        )

    private fun ways(): Map<String, Any?> =
        mapOf(
            "possible" to NoticeWay.entries.filter { it.isHere(context) }.map { it.label },
            "chosen" to NoticeWay.chosen(context)?.label,
            "maker" to Maker.ofThisPhone()?.label,
        )

    /** Asks for an address in the way that the user has chosen, else in the first that gives one. */
    private fun register(vapidKey: String) =
        registrar.execute {
            val chosen = NoticeWay.chosen(context)
            // Another way than the one in use would only cost battery.
            if (chosen != null && chosen != NoticeWay.GOOGLE) GooglePush.unregister(context)
            if (chosen != null && chosen != NoticeWay.UNIFIED_PUSH) UnifiedPush.unregister(context)
            if (chosen == NoticeWay.OWN_CONNECTION) {
                ConnectionService.start(context)
                return@execute
            }
            ConnectionService.stop(context)

            val address = if (chosen == NoticeWay.UNIFIED_PUSH) null else GooglePush.register(context, vapidKey)
            if (address != null) {
                UnifiedPush.unregister(context)
                tellApp("address", "address" to address)
            } else if (chosen == NoticeWay.GOOGLE || !UnifiedPush.register(context, vapidKey)) {
                // The distributor says itself what the address is, or that there is none.
                tellApp("none")
            }
        }

    private fun unregister() =
        registrar.execute {
            ConnectionService.stop(context)
            UnifiedPush.unregister(context)
            GooglePush.unregister(context)
        }

    companion object {
        /** Any number below 65536 that no other dialog has. */
        private const val ALLOW = 4300

        /** Asking for an address takes a while, and one has to be over before the next. */
        private val registrar = Executors.newSingleThreadExecutor()
        private val main = Handler(Looper.getMainLooper())

        /** That of the app's window, if it has one. */
        @Volatile private var current: PushChannel? = null

        /** Tells Dart if the app has a window: without one it registers anew when it starts. */
        fun tellApp(
            what: String,
            vararg more: Pair<String, String>,
        ) {
            main.post { current?.tell(what, *more) }
        }

        /** Hands [signal] to Dart if the app is in front. */
        fun handToApp(signal: Signal): Boolean {
            val app = current ?: return false
            if (!app.inFront || app.events == null) return false
            tellApp("signal", "room" to signal.room, "event" to signal.event)
            return true
        }
    }
}
