# SPDX-License-Identifier: AGPL-3.0-only
#
# What R8 must leave alone in the release build of an app with this plugin:
# the core library and the Kotlin code find each other by these names through
# JNI.

# core/usir-platform/src/android.rs
-keep class org.usir.core.CoreLibrary {
    native <methods>;
}

# core/usir-notify/src/android.rs
-keep class org.usir.core.Notices {
    native <methods>;
}

# core/usir-notify/src/android/connection.rs
-keep class org.usir.core.Connection {
    native <methods>;
}
-keep interface org.usir.core.Connection$Phone {
    <methods>;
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
