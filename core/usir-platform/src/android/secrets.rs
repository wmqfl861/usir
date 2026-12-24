// SPDX-License-Identifier: AGPL-3.0-only

//! The secrets on Android: `SecretFiles.kt` in `app/rust_builder/` keeps each
//! in a file, encrypted with a key of the phone's secure hardware.

use async_trait::async_trait;
use jni::errors::Result as JavaResult;
use jni::objects::{JByteArray, JValue};
use jni::{Env, JavaVM, jni_sig, jni_str};
use usir_types::secret_store::codes;
use usir_types::{ErrorKind, Result, SecretAccess, SecretBytes, SecretStore, UsirError};

use super::Android;

pub(crate) struct SecretFiles;

#[async_trait]
impl SecretStore for SecretFiles {
    async fn get(&self, name: &str) -> Result<Option<SecretBytes>> {
        let name = name.to_owned();
        in_kotlin("read", move |env, android| {
            let name = env.new_string(name)?;
            let secret = env
                .call_static_method(
                    &android.secret_files,
                    jni_str!("get"),
                    jni_sig!((android.content.Context, java.lang.String) -> [jbyte]),
                    &[JValue::Object(&android.context), JValue::Object(&name)],
                )?
                .l()?;
            if secret.is_null() {
                return Ok(None);
            }
            let secret = env.cast_local::<JByteArray<'_>>(secret)?;
            let bytes = SecretBytes::new(env.convert_byte_array(&secret)?);
            wipe(env, &secret, bytes.len())?;
            Ok(Some(bytes))
        })
        .await
    }

    async fn put_with_access(&self, name: &str, secret: SecretBytes, access: SecretAccess) -> Result<()> {
        let name = name.to_owned();
        let while_unlocked = access == SecretAccess::WhileUnlocked;
        in_kotlin("store", move |env, android| {
            let name = env.new_string(name)?;
            let bytes = env.byte_array_from_slice(secret.expose())?;
            let stored = env.call_static_method(
                &android.secret_files,
                jni_str!("put"),
                jni_sig!((android.content.Context, java.lang.String, [jbyte], jboolean)),
                &[
                    JValue::Object(&android.context),
                    JValue::Object(&name),
                    JValue::Object(&bytes),
                    JValue::Bool(while_unlocked),
                ],
            );
            wipe(env, &bytes, secret.len())?;
            stored.map(|_| ())
        })
        .await
    }

    async fn delete(&self, name: &str) -> Result<()> {
        let name = name.to_owned();
        in_kotlin("delete", move |env, android| {
            let name = env.new_string(name)?;
            env.call_static_method(
                &android.secret_files,
                jni_str!("delete"),
                jni_sig!((android.content.Context, java.lang.String)),
                &[JValue::Object(&android.context), JValue::Object(&name)],
            )?;
            Ok(())
        })
        .await
    }
}

/// Runs `work` on a thread that may wait for the secure hardware and the disk.
async fn in_kotlin<T, F>(step: &'static str, work: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(&mut Env<'_>, &'static Android) -> JavaResult<T> + Send + 'static,
{
    let android = super::get()?;
    tokio::task::spawn_blocking(move || JavaVM::singleton()?.attach_current_thread_for_scope(|env| work(env, android)))
        .await
        .map_err(|e| UsirError::internal(format!("{step} a secret: {e}")))?
        .map_err(|e| failure(step, &e))
}

/// What went wrong, with the code that the message of an exception begins
/// with, if it is one of ours. The messages of the Keystore name neither the
/// secret nor its contents.
fn failure(step: &str, error: &jni::errors::Error) -> UsirError {
    let jni::errors::Error::CaughtJavaException { name, msg, .. } = error else {
        return UsirError::internal(format!("{step} a secret: {error}"));
    };
    let (code, why) = msg.split_once(": ").unwrap_or_default();
    let kind = match code {
        codes::LOCKED => ErrorKind::Unavailable,
        codes::LOST => ErrorKind::Internal,
        _ => return UsirError::internal(format!("{step} a secret: {name}: {msg}")),
    };
    UsirError::new(kind, code, format!("{step} a secret: {why}"))
}

/// Java's copy of a secret stays in memory until the garbage collector uses
/// the place for something else, so it is overwritten.
fn wipe(env: &Env<'_>, bytes: &JByteArray<'_>, len: usize) -> JavaResult<()> {
    bytes.set_region(env, 0, &vec![0; len])
}
