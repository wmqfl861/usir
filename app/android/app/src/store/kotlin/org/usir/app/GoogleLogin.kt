// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app

import android.annotation.SuppressLint
import android.app.Activity
import androidx.credentials.CredentialManager
import androidx.credentials.CredentialManagerCallback
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetCredentialResponse
import androidx.credentials.exceptions.GetCredentialCancellationException
import androidx.credentials.exceptions.GetCredentialException
import com.google.android.libraries.identity.googleid.GetSignInWithGoogleOption
import com.google.android.libraries.identity.googleid.GoogleIdTokenCredential
import io.flutter.plugin.common.MethodChannel

/**
 * Google's own dialog for logging in, on phones that have Google's services. Parts of it are
 * closed source, so only the app of the stores has it.
 */
internal class GoogleLogin(private val activity: Activity) {
    /**
     * Has the user choose an account, and gives a token that is made out to [clientId] and has
     * [nonce] in it as it is. "closed" when the user closed it, and "none" when it does not work
     * here, whatever the reason: there is Google's page in the browser as well.
     */
    @SuppressLint("CredentialManagerMisuse") // A phone without an account of Google is one reason of many.
    fun show(
        clientId: String,
        nonce: String,
        reply: MethodChannel.Result,
    ) {
        val option = GetSignInWithGoogleOption.Builder(clientId).setNonce(nonce).build()
        val request = GetCredentialRequest.Builder().addCredentialOption(option).build()
        val callback =
            object : CredentialManagerCallback<GetCredentialResponse, GetCredentialException> {
                override fun onResult(result: GetCredentialResponse) = reply.success(tokenIn(result) ?: "none")

                override fun onError(e: GetCredentialException) = reply.success(if (isByUser(e)) "closed" else "none")
            }
        CredentialManager
            .create(activity)
            .getCredentialAsync(activity, request, null, activity::runOnUiThread, callback)
    }

    private fun tokenIn(result: GetCredentialResponse): Map<String, String>? =
        try {
            mapOf("token" to GoogleIdTokenCredential.createFrom(result.credential.data).idToken)
        } catch (_: Exception) {
            null
        }

    /**
     * Much of what goes wrong calls itself cancelled, such as an app that Google does not know.
     * Someone who closed nothing would press the button again and again.
     */
    private fun isByUser(e: GetCredentialException): Boolean =
        e is GetCredentialCancellationException && e.errorMessage?.contains("user", ignoreCase = true) == true
}
