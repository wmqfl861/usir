// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import androidx.annotation.RequiresApi

/**
 * The system's dialog in which the user shows that this phone is theirs: with a fingerprint
 * or their face, or with what they type to unlock it. Answers with the names of `OwnerCheck`.
 */
internal class OwnerDialog(private val activity: Activity) {
    /** Gets the answer while the dialog is open. */
    private var waiting: ((String) -> Unit)? = null

    fun show(
        reason: String,
        answer: (String) -> Unit,
    ) {
        val keyguard = activity.getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
        when {
            !keyguard.isDeviceSecure -> answer(NO_SCREEN_LOCK)
            waiting != null -> answer(CLOSED)
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.R -> {
                waiting = answer
                ask(reason)
            }
            else -> {
                // What there is on older systems. It asks for what unlocks the phone, and on
                // some phones for a fingerprint as well. Android 10 has the newer dialog too, but
                // there it does not open for the PIN on a phone without a sensor for fingerprints
                // (https://developer.android.com/jetpack/androidx/releases/biometric, 1.2.0-alpha04).
                @Suppress("DEPRECATION")
                val unlock = keyguard.createConfirmDeviceCredentialIntent(reason, null)
                waiting = answer
                activity.startActivityForResult(unlock, REQUEST)
            }
        }
    }

    /** Whether it was the answer to this dialog. */
    fun onActivityResult(
        requestCode: Int,
        resultCode: Int,
    ): Boolean {
        if (requestCode != REQUEST) return false
        done(if (resultCode == Activity.RESULT_OK) CONFIRMED else CLOSED)
        return true
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun ask(reason: String) {
        val dialog =
            BiometricPrompt
                .Builder(activity)
                .setTitle(reason)
                // Whatever unlocks the phone will do: who can deceive the face check of a phone
                // is in it already.
                .setAllowedAuthenticators(Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL)
                .build()
        dialog.authenticate(
            CancellationSignal(),
            activity.mainExecutor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = done(CONFIRMED)

                override fun onAuthenticationError(
                    errorCode: Int,
                    errString: CharSequence,
                ) = done(CLOSED)
            },
        )
    }

    private fun done(answer: String) {
        waiting?.invoke(answer)
        waiting = null
    }

    private companion object {
        const val REQUEST = 0x0501
        const val CONFIRMED = "confirmed"
        const val CLOSED = "closed"
        const val NO_SCREEN_LOCK = "noScreenLock"
    }
}
