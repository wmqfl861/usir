// SPDX-License-Identifier: AGPL-3.0-only

//! The way in from Kotlin: `org.usir.core.Notices` in `app/rust_builder/`.

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JString};
use jni::sys::jint;
use jni::{EnvUnowned, jni_mangle};

use crate::entry::notice_json;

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
        env.new_string(notice_json(&data_dir, &room, &event, limit_ms))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
