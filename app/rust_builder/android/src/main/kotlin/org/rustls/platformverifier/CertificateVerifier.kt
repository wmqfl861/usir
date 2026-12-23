// SPDX-License-Identifier: AGPL-3.0-only

package org.rustls.platformverifier

import android.content.Context
import android.net.http.X509TrustManagerExtensions
import java.io.ByteArrayInputStream
import java.security.KeyStore
import java.security.cert.CertPathValidatorException
import java.security.cert.CertificateException
import java.security.cert.CertificateFactory
import java.security.cert.CertificateParsingException
import java.security.cert.X509Certificate
import java.util.Date
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager

/**
 * Checks the certificate of every HTTPS server the core library connects to,
 * with the trust manager that Android gives each app.
 *
 * This is the Android side of the Rust crate `rustls-platform-verifier` 0.7.1,
 * which calls it through JNI and finds it by name: the package, the class, the
 * method, the fields and the status codes are the crate's
 * (`src/verification/android.rs` there), and R8 has to keep them
 * (`consumer-rules.pro`). The crate itself checks the server's name afterwards.
 *
 * It stands in for the component that the crate publishes. That one looks for
 * revocation lists on the network and refuses good certificates when it finds
 * none, and it trusts the certificate authorities that users have installed
 * (docs/adr/0016).
 */
@Suppress("unused") // Only Rust calls it.
internal object CertificateVerifier {
    private const val OK = 0
    private const val EXPIRED = 2
    private const val UNKNOWN_CERT = 3
    private const val INVALID_ENCODING = 5
    private const val INVALID_EXTENSION = 6

    /** Goes by the app's network security configuration. */
    private val trustManager by lazy {
        val factory = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
        factory.init(null as KeyStore?)
        X509TrustManagerExtensions(factory.trustManagers.filterIsInstance<X509TrustManager>().first())
    }

    @JvmStatic
    @Suppress("UNUSED_PARAMETER")
    fun verifyCertificateChain(
        context: Context,
        serverName: String,
        authMethod: String,
        allowedEkus: Array<String>,
        ocspResponse: ByteArray?,
        time: Long,
        certChain: Array<ByteArray>,
    ): VerificationResult {
        val chain =
            try {
                val factory = CertificateFactory.getInstance("X.509")
                certChain.map { factory.generateCertificate(ByteArrayInputStream(it)) as X509Certificate }
            } catch (_: CertificateException) {
                return VerificationResult(INVALID_ENCODING)
            }
        val server = chain.first()

        // The trust manager checks this too, but its answer does not tell a
        // certificate that has expired from one that nobody vouches for.
        try {
            server.checkValidity(Date(time))
        } catch (_: CertificateException) {
            return VerificationResult(EXPIRED)
        }

        if (!isFor(allowedEkus, server)) {
            return VerificationResult(INVALID_EXTENSION)
        }

        try {
            trustManager.checkServerTrusted(chain.toTypedArray(), authMethod, serverName)
        } catch (e: CertificateException) {
            return VerificationResult(UNKNOWN_CERT, reason(e))
        }
        return VerificationResult(OK)
    }

    /** Whether the certificate may be used for one of `purposes`; one that names none may be used for all. */
    private fun isFor(
        purposes: Array<String>,
        certificate: X509Certificate,
    ): Boolean {
        val named =
            try {
                certificate.extendedKeyUsage
            } catch (_: CertificateParsingException) {
                return false
            }
        return named == null || named.any { it in purposes }
    }

    /** Why a chain was refused. The crate logs it, so it does not quote the certificates as the messages of exceptions do. */
    private fun reason(error: CertificateException): String =
        generateSequence<Throwable>(error) { it.cause }
            .filterIsInstance<CertPathValidatorException>()
            .firstOrNull()
            ?.reason
            ?.toString()
            ?: error.javaClass.simpleName
}

/** What the crate reads: the status, and the reason, which has to be there when a chain is refused. */
@Suppress("unused")
internal class VerificationResult(
    @JvmField val code: Int,
    @JvmField val message: String? = null,
)
