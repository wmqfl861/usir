// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.net.ConnectivityManager
import android.net.Network
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import org.usir.app.MainActivity
import org.usir.app.R
import org.usir.core.Connection
import org.usir.core.Signal
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * The app's own connection to the account's homeserver, for a phone that no push service reaches
 * (docs/adr/0027-push-on-android.md). It is there while the user wants it, also when the app is
 * closed or the phone has been started anew.
 *
 * The system leaves the app running and lets it use the network while the phone sleeps, in return
 * for a notification that is always there.
 */
class ConnectionService :
    Service(),
    Connection.Phone {
    private lateinit var connection: Connection
    private lateinit var alarms: AlarmManager
    private lateinit var networks: ConnectivityManager
    private lateinit var wakeLock: PowerManager.WakeLock

    /** Whether the system tells of networks. */
    private var isTold = false

    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadScheduledExecutor()

    private val alarm =
        AlarmManager.OnAlarmListener {
            keepAwake()
            connection.alarm()
        }

    private val network =
        object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) = tell(true)

            override fun onLost(network: Network) = tell(false)

            private fun tell(isThere: Boolean) {
                keepAwake()
                connection.network(isThere)
            }
        }

    override fun onCreate() {
        connection = Connection(this, this)
        running = connection
        alarms = getSystemService(ALARM_SERVICE) as AlarmManager
        networks = getSystemService(CONNECTIVITY_SERVICE) as ConnectivityManager
        val power = getSystemService(POWER_SERVICE) as PowerManager
        wakeLock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, NAME).apply { setReferenceCounted(false) }
        isTold = tellOfNetworks()
        // Then there may be one. The connection tries again by itself when it cannot get through.
        if (!isTold) connection.network(true)
        worker.execute { stay(FIRST_PAUSE_S) }
    }

    /**
     * False when the system does not: Android 11 can take this app for the system itself, by a
     * mistake of its own, until it is started anew (https://issuetracker.google.com/issues/175055271).
     */
    private fun tellOfNetworks(): Boolean =
        try {
            networks.registerDefaultNetworkCallback(network)
            true
        } catch (e: SecurityException) {
            Log.w(TAG, "the system does not tell of networks")
            false
        }

    override fun onStartCommand(
        intent: Intent?,
        flags: Int,
        startId: Int,
    ): Int {
        val isShown =
            try {
                startForeground(NOTICE, notice())
                true
            } catch (e: IllegalStateException) {
                // The system has ended the app, started this anew and does not let it go on like that.
                Log.w(TAG, "no connection until the user opens the app")
                false
            }
        stayOrGo(this, isShown)
        return START_STICKY
    }

    override fun onDestroy() {
        running = null
        if (isTold) networks.unregisterNetworkCallback(network)
        connection.close()
        worker.shutdown()
    }

    override fun onBind(intent: Intent): IBinder? = null

    /** On [worker], until the service or the login ends. */
    private fun stay(pauseS: Long) {
        val end = connection.stay(kept(this).getString(MARK, null))
        maySleep(0)
        Log.i(TAG, "the connection has ended: $end")
        when (end) {
            Connection.End.CLOSED -> {}
            Connection.End.SIGNED_OUT -> {
                stop(this)
                RegistrationJob.cancel(this)
            }
            Connection.End.FAILED ->
                worker.schedule({ stay((pauseS * 2).coerceAtMost(LONGEST_PAUSE_S)) }, pauseS, TimeUnit.SECONDS)
        }
    }

    override fun stayAwake() {
        alarms.cancel(alarm)
        keepAwake()
    }

    override fun maySleep(alarmMs: Long) {
        if (alarmMs > 0) {
            val at = SystemClock.elapsedRealtime() + alarmMs
            alarms.setExact(AlarmManager.ELAPSED_REALTIME_WAKEUP, at, NAME, alarm, main)
        }
        wakeLock.release()
    }

    override fun arrived(
        room: String,
        event: String,
    ) {
        Arrival.take(this, Signal(room, event))
    }

    /** It is on the disk before the connection goes on: from there it asks when it starts anew. */
    @SuppressLint("ApplySharedPref")
    override fun remember(mark: String) {
        kept(this).edit().putString(MARK, mark).commit()
    }

    /** The core library takes a moment to hear of something. */
    private fun keepAwake() = wakeLock.acquire(LONGEST_STEP_MS)

    /** The one that is always there. The user can turn it off in the settings of the phone. */
    private fun notice(): Notification {
        NotificationManagerCompat.from(this).createNotificationChannel(
            NotificationChannelCompat
                .Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_LOW)
                .setName(getString(R.string.notice_channel_connection))
                .setShowBadge(false)
                .build(),
        )
        val app = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return NotificationCompat
            .Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.notice)
            .setContentTitle(getString(R.string.notice_connected))
            .setContentText(getString(R.string.notice_connected_why))
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            // Before Android 8, which has the channel for it.
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setVisibility(NotificationCompat.VISIBILITY_SECRET)
            .setShowWhen(false)
            .setOngoing(true)
            .setContentIntent(PendingIntent.getActivity(this, NOTICE, app, PendingIntent.FLAG_IMMUTABLE))
            .build()
    }

    companion object {
        /** For logs of the system, which say what keeps a phone awake. */
        private const val NAME = "usir:connection"
        private const val CHANNEL = "connection"

        /** [MessageNotice] has the other. */
        private const val NOTICE = 2

        /** [Connection.Phone.stayAwake] says so. */
        private const val LONGEST_STEP_MS = 60_000L

        private const val FIRST_PAUSE_S = 60L
        private const val LONGEST_PAUSE_S = 3_600L

        private const val WANTED = "wanted"
        private const val MARK = "mark"

        /** The one that is there. */
        @SuppressLint("StaticFieldLeak")
        @Volatile
        private var running: Connection? = null

        /** It has been asked for, and has not shown its notification yet. */
        private var isAwaited = false

        /** The user wants it from now on, until [stop]. */
        fun start(context: Context) {
            kept(context).edit().putBoolean(WANTED, true).apply()
            resume(context)
        }

        /** The next [start] is about what comes after it. */
        @Synchronized
        fun stop(context: Context) {
            kept(context).edit().clear().apply()
            // The system ends the whole app if the service goes while it is awaited. So it is left to
            // [stayOrGo].
            if (isAwaited) return
            running = null
            context.stopService(Intent(context, ConnectionService::class.java))
        }

        /** The service has shown its notification, or may not. It goes if nobody wants it by now. */
        @Synchronized
        private fun stayOrGo(
            service: ConnectionService,
            isShown: Boolean,
        ) {
            isAwaited = false
            if (isShown && kept(service).getBoolean(WANTED, false)) return
            running = null
            service.stopSelf()
        }

        /**
         * Starts it if the user wants it, but not twice: that would bring back the notification
         * when they have removed it.
         */
        @Synchronized
        fun resume(context: Context) {
            if (running != null || isAwaited || !kept(context).getBoolean(WANTED, false)) return
            try {
                ContextCompat.startForegroundService(context, Intent(context, ConnectionService::class.java))
                isAwaited = true
            } catch (e: IllegalStateException) {
                Log.w(TAG, "no connection until the user opens the app")
            }
        }

        /** The user has left the app, and hears of messages only from here. */
        fun left() {
            running?.left()
        }

        private fun kept(context: Context): SharedPreferences =
            context.getSharedPreferences("connection", Context.MODE_PRIVATE)
    }
}

/** The phone has been started, or the app updated: both have ended the connection. */
class ConnectionEndedReceiver : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        if (intent.action in ENDS) ConnectionService.resume(context)
    }

    private companion object {
        val ENDS = setOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)
    }
}
