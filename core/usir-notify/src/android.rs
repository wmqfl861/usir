// SPDX-License-Identifier: AGPL-3.0-only

//! The way in from Kotlin: `org.usir.core.Notices` in `app/rust_builder/`,
//! and for the app's own connection `connection.rs`.

mod connection;

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JString};
#[cfg(debug_assertions)]
use jni::sys::jboolean;
use jni::sys::jint;
use jni::{EnvUnowned, jni_mangle};

use crate::entry::{self, notice_json, signal_json};
#[cfg(debug_assertions)]
use crate::stand_in;

/// `Notices.open(byte[])`: which message the body of a web push is about, as
/// JSON; see [`crate::webpush::Signal`]. Null when it is not for this phone.
#[jni_mangle("org.usir.core.Notices")]
pub fn open<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    push: JByteArray<'caller>,
) -> JString<'caller> {
    env.with_env(|env| -> jni::errors::Result<_> {
        let push = env.convert_byte_array(&push)?;
        match signal_json(&*usir_platform::secret_store(), &push) {
            Some(signal) => env.new_string(signal),
            None => Ok(JString::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `Notices.register(String, String, int)`: tells the server of the account
/// where the phone's push service finds it now. How that ended is as
/// [`entry::register`] says.
#[jni_mangle("org.usir.core.Notices")]
pub fn register<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    data_dir: JString<'caller>,
    address: JString<'caller>,
    limit_ms: jint,
) -> JString<'caller> {
    env.with_env(|env| -> jni::errors::Result<_> {
        let (data_dir, address) = (data_dir.try_to_string(env)?, address.try_to_string(env)?);
        let limit_ms = u32::try_from(limit_ms).unwrap_or(0);
        let secrets = usir_platform::secret_store();
        env.new_string(entry::register(&data_dir, &secrets, &address, limit_ms))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `PushStandIn.seal(String, String)` of the debug app: the body of a push
/// about `event` of `room` for this phone, or null if that fails.
#[cfg(debug_assertions)]
#[jni_mangle("org.usir.app.PushStandIn")]
pub fn seal<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    room: JString<'caller>,
    event: JString<'caller>,
) -> JByteArray<'caller> {
    env.with_env(|env| -> jni::errors::Result<_> {
        let (room, event) = (room.try_to_string(env)?, event.try_to_string(env)?);
        match entry::seal(&*usir_platform::secret_store(), &room, &event) {
            Ok(push) => env.byte_array_from_slice(&push),
            Err(_) => Ok(JByteArray::null()),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `PushStandIn.logIn(String, String, String, boolean)` of the debug app: from
/// now on this phone looks as if somebody had logged in with `token` at
/// `server`, and the app had registered it for push; see `stand_in`. Whether
/// that went well.
#[cfg(debug_assertions)]
#[jni_mangle("org.usir.app.PushStandIn")]
pub fn log_in<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    data_dir: JString<'caller>,
    server: JString<'caller>,
    token: JString<'caller>,
    shows_all: jboolean,
) -> jboolean {
    env.with_env(|env| -> jni::errors::Result<_> {
        let data_dir = data_dir.try_to_string(env)?;
        let (server, token) = (server.try_to_string(env)?, token.try_to_string(env)?);
        let secrets = usir_platform::secret_store();
        let logged_in = stand_in::log_in(&data_dir, &secrets, &server, &token, shows_all);
        let registered = logged_in.and_then(|()| stand_in::make_push_keys(&*secrets, stand_in::DEVICE));
        Ok(registered.is_ok())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// `Notices.ask(String, String, String, int)`: the notice for `event` of
/// `room`, as JSON; see [`crate::Notice`].
#[jni_mangle("org.usir.core.Notices")]
pub fn ask<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    data_dir: JString<'caller>,
    room: JString<'caller>,
    event: JString<'caller>,
    limit_ms: jint,
) -> JString<'caller> {
    env.with_env(|env| -> jni::errors::Result<_> {
        let data_dir = data_dir.try_to_string(env)?;
        let (room, event) = (room.try_to_string(env)?, event.try_to_string(env)?);
        let limit_ms = u32::try_from(limit_ms).unwrap_or(0);
        let secrets = usir_platform::secret_store();
        env.new_string(notice_json(&data_dir, &secrets, &room, &event, limit_ms))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
