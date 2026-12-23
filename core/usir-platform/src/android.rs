// SPDX-License-Identifier: AGPL-3.0-only

//! The way in from Kotlin: `org.usir.core.CoreLibrary` in `app/rust_builder/`.

mod entropy;
pub(crate) mod secrets;

use std::sync::OnceLock;

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JObject};
use jni::refs::Global;
use jni::{EnvUnowned, jni_mangle, jni_str};
use usir_types::{Result, UsirError};

/// What Kotlin hands over.
pub(crate) struct Android {
    /// The application context.
    context: Global<JObject<'static>>,
    /// `org.usir.core.SecretFiles`. Kept, because only a call from Kotlin
    /// finds the classes of the app by their names.
    secret_files: Global<JClass<'static>>,
}

static ANDROID: OnceLock<Android> = OnceLock::new();

/// What Kotlin handed over, or an error if it has not.
pub(crate) fn get() -> Result<&'static Android> {
    ANDROID.get().ok_or_else(|| {
        UsirError::internal("the Android side is not set up: load the library with org.usir.core.CoreLibrary")
    })
}

/// `CoreLibrary.setUp(Context)`, called once per process with the application
/// context. Keeps the context and its class loader, through which
/// rustls-platform-verifier finds `CertificateVerifier.kt`. A failure is a
/// `RuntimeException` in Kotlin.
#[jni_mangle("org.usir.core.CoreLibrary")]
pub fn set_up<'caller>(mut env: EnvUnowned<'caller>, _class: JClass<'caller>, context: JObject<'caller>) {
    env.with_env(|env| -> jni::errors::Result<()> {
        let secret_files = env.find_class(jni_str!("org/usir/core/SecretFiles"))?;
        let android = Android {
            context: env.new_global_ref(&context)?,
            secret_files: env.new_global_ref(secret_files)?,
        };
        rustls_platform_verifier::android::init_with_env(env, context)?;
        // Only the first call counts, and Kotlin makes only one.
        let _ = ANDROID.set(android);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}
