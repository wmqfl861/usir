// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.push

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.util.Log
import org.usir.core.Notices
import org.usir.core.Registration
import java.util.concurrent.Executors

/**
 * Has a push service give out an address for this phone, and the server of the account know it
 * (docs/adr/0027-push-on-android.md).
 *
 * Dart hears of the address and tells the server, or the user what is wrong with it. But the app may
 * not be there, or may be stopped at any moment, so that [RegistrationJob] tells the server of a new
 * address, for which the core library is enough. It also asks for the address once a day, as the app
 * does at every start: nobody says when the server has dropped the registration.
 */
internal object Registrar {
    private const val VAPID_KEY = "vapid"
    private const val ADDRESS = "address"

    /** Less than the minute that the system gives [RegistrationJob] at least. */
    private const val TELL_WITHIN_MS = 40_000

    /** Most of it takes a while, and one thing has to be over before the next. */
    private val queue = Executors.newSingleThreadExecutor()

    /** From now on pushes are to come to this phone, from whoever has [vapidKey]. */
    fun register(
        context: Context,
        vapidKey: String,
    ) = queue.execute {
        kept(context).edit().putString(VAPID_KEY, vapidKey).apply()
        RegistrationJob.renewDaily(context)
        ask(context, vapidKey)
    }

    /** None are to come any more. */
    fun unregister(context: Context) =
        queue.execute {
            kept(context).edit().clear().apply()
            RegistrationJob.cancel(context)
            ConnectionService.stop(context)
            UnifiedPush.unregister(context)
            GooglePush.unregister(context)
        }

    /** A push service finds this phone at [address] from now on. */
    fun found(
        context: Context,
        address: String,
    ) {
        val isNew = kept(context).getString(ADDRESS, null) != address
        kept(context).edit().putString(ADDRESS, address).apply()
        PushChannel.tellApp("address", "address" to address)
        if (isNew || !PushChannel.isInFront) RegistrationJob.tellServer(context)
    }

    /** It does not any more. */
    fun lost(context: Context) {
        kept(context).edit().remove(ADDRESS).apply()
        PushChannel.tellApp("withdrawn")
    }

    /** Asks for the address again, which can be the same, and then calls [then]. */
    fun renew(
        context: Context,
        then: () -> Unit,
    ) = queue.execute {
        kept(context).getString(VAPID_KEY, null)?.let { ask(context, it) }
        then()
    }

    /** In the way that the user has chosen, else in the first that gives one. */
    private fun ask(
        context: Context,
        vapidKey: String,
    ) {
        val chosen = NoticeWay.chosen(context)
        // Another way than the one in use would only cost battery.
        if (chosen != null && chosen != NoticeWay.GOOGLE) GooglePush.unregister(context)
        if (chosen != null && chosen != NoticeWay.UNIFIED_PUSH) UnifiedPush.unregister(context)
        if (chosen == NoticeWay.OWN_CONNECTION) {
            kept(context).edit().remove(ADDRESS).apply()
            ConnectionService.start(context)
            return
        }
        ConnectionService.stop(context)

        val address = if (chosen == NoticeWay.UNIFIED_PUSH) null else GooglePush.register(context, vapidKey)
        if (address != null) {
            UnifiedPush.unregister(context)
            found(context, address)
        } else if (chosen == NoticeWay.GOOGLE || !UnifiedPush.register(context, vapidKey)) {
            // The distributor says itself what the address is, or that there is none.
            PushChannel.tellApp("none")
        }
    }

    /** Tells the server where this phone is found, and then calls [then] with whether it knows. */
    fun tellServer(
        context: Context,
        then: (Boolean) -> Unit,
    ) = queue.execute {
        val address = kept(context).getString(ADDRESS, null)
        val end = address?.let { Notices.register(context, it, TELL_WITHIN_MS) } ?: Registration.NOT_WANTED
        Log.i(TAG, "the server hears of the address: ${end.name.lowercase()}")
        if (end == Registration.SIGNED_OUT) RegistrationJob.cancel(context)
        then(end != Registration.FAILED)
    }

    private fun kept(context: Context): SharedPreferences =
        context.getSharedPreferences("registration", Context.MODE_PRIVATE)
}

/** Does what [Registrar] has to do while the app is closed, as soon as the phone has a network. */
class RegistrationJob : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        if (params.jobId == RENEW) {
            Registrar.renew(applicationContext) { jobFinished(params, false) }
        } else {
            Registrar.tellServer(applicationContext) { knows -> jobFinished(params, !knows) }
        }
        return true
    }

    /** The system has no time for it any more, or the network is gone: again later. */
    override fun onStopJob(params: JobParameters): Boolean = true

    internal companion object {
        /** No library in the app has any jobs. */
        private const val RENEW = 1
        private const val TELL = 2

        private const val DAY_MS = 24 * 3_600_000L

        /** Asks for the address again when the app has not done so for a day, and every day from then on. */
        fun renewDaily(context: Context) {
            // At some time in the last hours of each day.
            val job = job(context, RENEW).setPeriodic(DAY_MS, DAY_MS / 4).build()
            scheduler(context) { schedule(job) }
        }

        /** Tells the server of the address, and tries again when that fails, each time after a longer pause. */
        fun tellServer(context: Context) {
            val job = job(context, TELL)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                // At once, also while the phone sleeps. The system lets an app do so only for a while each day.
                val atOnce = job.setExpedited(true).build()
                if (scheduler(context) { schedule(atOnce) } == JobScheduler.RESULT_SUCCESS) return
                job.setExpedited(false)
            }
            val later = job.build()
            scheduler(context) { schedule(later) }
        }

        /** Until the app registers again: the server is not to hear every day from a phone whose login is over. */
        fun cancel(context: Context) {
            scheduler(context) { cancel(RENEW) }
            scheduler(context) { cancel(TELL) }
        }

        /**
         * What the phone's scheduler answers to [ask], or null when it throws, which it does on some phones
         * whatever the job is; WorkManager is prepared for that, too. The app can do without: it asks for
         * the address and tells the server itself whenever it is open.
         */
        private inline fun <T> scheduler(
            context: Context,
            ask: JobScheduler.() -> T,
        ): T? =
            try {
                (context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler).ask()
            } catch (e: RuntimeException) {
                Log.w(TAG, "the phone's scheduler does not work", e)
                null
            }

        private fun job(
            context: Context,
            id: Int,
        ): JobInfo.Builder =
            JobInfo
                .Builder(id, ComponentName(context, RegistrationJob::class.java))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                // Also after the phone has been started anew.
                .setPersisted(true)
    }
}
