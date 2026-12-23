// SPDX-License-Identifier: AGPL-3.0-only

//! The way in from Kotlin: `org.usir.core.CoreLibrary` in `app/rust_builder/`.

use std::sync::atomic::{AtomicBool, Ordering};

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JObject};
use jni::{EnvUnowned, jni_mangle};

static READY: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_ready() -> bool {
    READY.load(Ordering::Acquire)
}

/// `CoreLibrary.setUp(Context)`, called once per process with the application
/// context. Keeps the context and its class loader, through which
/// rustls-platform-verifier finds `CertificateVerifier.kt`. A failure is a
/// `RuntimeException` in Kotlin.
#[jni_mangle("org.usir.core.CoreLibrary")]
pub fn set_up<'caller>(mut env: EnvUnowned<'caller>, _class: JClass<'caller>, context: JObject<'caller>) {
    env.with_env(|env| -> jni::errors::Result<()> {
        rustls_platform_verifier::android::init_with_env(env, context)?;
        READY.store(true, Ordering::Release);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}
