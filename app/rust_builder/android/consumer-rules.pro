# SPDX-License-Identifier: AGPL-3.0-only
#
# What R8 must leave alone in the release build of an app with this plugin:
# the core library finds these by name through JNI, and no Kotlin or Java code
# refers to them.

# core/usir-platform/src/android.rs
-keep class org.usir.core.CoreLibrary {
    native <methods>;
}

# core/usir-platform/src/android/secrets.rs
-keep class org.usir.core.SecretFiles {
    public static *** get(...);
    public static *** put(...);
    public static *** delete(...);
}

# The Rust crate rustls-platform-verifier, src/verification/android.rs
-keep class org.rustls.platformverifier.CertificateVerifier {
    public static *** verifyCertificateChain(...);
}
-keep class org.rustls.platformverifier.VerificationResult {
    <fields>;
}
