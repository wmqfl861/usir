// SPDX-License-Identifier: AGPL-3.0-only

//! The app's own connection: `org.usir.core.Connection` in
//! `app/rust_builder/`.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::refs::Global;
use jni::sys::{jboolean, jint};
use jni::{Env, EnvUnowned, JValueOwned, JavaVM, jni_mangle, jni_sig, jni_str};
use tokio::sync::watch;
use usir_types::push::Arrived;

use crate::connection::{Phone, Told};
use crate::entry;

/// The connections that Kotlin has opened and not closed.
struct Connections {
    /// The number of the last one: no two have the same.
    last: jint,
    /// What Kotlin tells each.
    told: BTreeMap<jint, watch::Sender<Told>>,
}

static CONNECTIONS: Mutex<Connections> = Mutex::new(Connections {
    last: 0,
    told: BTreeMap::new(),
});

fn connections() -> MutexGuard<'static, Connections> {
    CONNECTIONS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Kotlin hears of the network and of the alarm on threads of the system, also
/// just after it has closed the connection.
fn tell(number: jint, what: impl FnOnce(&mut Told)) {
    if let Some(told) = connections().told.get(&number) {
        told.send_modify(what);
    }
}

/// `Connection.open()`: the number of a new one.
#[jni_mangle("org.usir.core.Connection")]
pub fn open<'caller>(_env: EnvUnowned<'caller>, _class: JClass<'caller>) -> jint {
    let mut all = connections();
    all.last += 1;
    let number = all.last;
    all.told.insert(number, watch::Sender::default());
    number
}

/// `Connection.network(int, boolean)`: the phone uses another network from now
/// on, or none.
#[jni_mangle("org.usir.core.Connection")]
pub fn network<'caller>(_env: EnvUnowned<'caller>, _class: JClass<'caller>, number: jint, is_there: jboolean) {
    tell(number, |told| {
        told.is_online = is_there;
        told.networks = told.networks.wrapping_add(is_there.into());
    });
}

/// `Connection.alarm(int)`: the alarm of [`Phone::may_sleep`] has gone off.
#[jni_mangle("org.usir.core.Connection")]
pub fn alarm<'caller>(_env: EnvUnowned<'caller>, _class: JClass<'caller>, number: jint) {
    tell(number, |told| told.alarms = told.alarms.wrapping_add(1));
}

/// `Connection.left(int)`: the user has left the app.
#[jni_mangle("org.usir.core.Connection")]
pub fn left<'caller>(_env: EnvUnowned<'caller>, _class: JClass<'caller>, number: jint) {
    tell(number, |told| told.leaves = told.leaves.wrapping_add(1));
}

/// `Connection.close(int)`: ends [`stay`], also one that has not begun yet.
#[jni_mangle("org.usir.core.Connection")]
pub fn close<'caller>(_env: EnvUnowned<'caller>, _class: JClass<'caller>, number: jint) {
    connections().told.remove(&number);
}

/// `Connection.stay(int, String, String, Connection.Phone)`: see
/// [`entry::stay`]. The mark can be null.
#[jni_mangle("org.usir.core.Connection")]
pub fn stay<'caller>(
    mut env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    number: jint,
    data_dir: JString<'caller>,
    mark: JString<'caller>,
    phone: JObject<'caller>,
) -> JString<'caller> {
    env.with_env(|env| -> jni::errors::Result<_> {
        let data_dir = data_dir.try_to_string(env)?;
        let mark = (!mark.is_null()).then(|| mark.try_to_string(env)).transpose()?;
        let phone = KotlinPhone(env.new_global_ref(&phone)?);
        let told = connections().told.get(&number).map(watch::Sender::subscribe);
        let ended = match told {
            Some(told) => entry::stay(&data_dir, &usir_platform::secret_store(), mark.as_deref(), &phone, told),
            None => "stopped",
        };
        env.new_string(ended)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// The `Connection.Phone` that Kotlin gives.
struct KotlinPhone(Global<JObject<'static>>);

impl KotlinPhone {
    /// Calls it, on the thread of the connection.
    fn call(
        &self,
        what: impl for<'local> FnOnce(&mut Env<'local>, &JObject<'static>) -> jni::errors::Result<JValueOwned<'local>>,
    ) {
        let called = JavaVM::singleton().and_then(|vm| vm.attach_current_thread(|env| what(env, &self.0).map(drop)));
        // [`entry::stay`] catches the panic and tells Kotlin, which begins
        // anew later.
        called.expect("the phone does what the connection needs");
    }
}

impl Phone for KotlinPhone {
    fn stay_awake(&self) {
        self.call(|env, phone| env.call_method(phone, jni_str!("stayAwake"), jni_sig!(()), &[]));
    }

    fn may_sleep(&self, alarm: Option<Duration>) {
        let alarm = alarm.map_or(0, |alarm| i64::try_from(alarm.as_millis()).unwrap_or(i64::MAX));
        self.call(|env, phone| env.call_method(phone, jni_str!("maySleep"), jni_sig!((jlong)), &[JValue::Long(alarm)]));
    }

    fn notify(&self, arrived: &Arrived) {
        self.call(|env, phone| {
            let room = env.new_string(arrived.room_id.as_str())?;
            let event = env.new_string(arrived.event_id.as_str())?;
            env.call_method(
                phone,
                jni_str!("arrived"),
                jni_sig!((java.lang.String, java.lang.String)),
                &[JValue::Object(&room), JValue::Object(&event)],
            )
        });
    }

    fn remember(&self, mark: &str) {
        self.call(|env, phone| {
            let mark = env.new_string(mark)?;
            env.call_method(
                phone,
                jni_str!("remember"),
                jni_sig!((java.lang.String)),
                &[JValue::Object(&mark)],
            )
        });
    }
}
