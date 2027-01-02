// SPDX-License-Identifier: AGPL-3.0-only

//! `account.json` in the app's data directory: which account is on this
//! phone and where its data is. What it says is so, and whatever lies beside
//! it that it does not name is left over (`places`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use usir_types::server_api::ServerAddress;
use usir_types::{DeviceId, Timestamp, UserId};

use super::Reason;
use super::places::Slot;

/// The version of the format. A file with a higher one is left as it is.
const VERSION: u64 = 1;

/// How many devices the file remembers.
const REMEMBERED: usize = 20;

/// What the file says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AccountFile {
    /// The account on this phone, logged in or not.
    pub(super) account: Option<Entry>,
    /// Why its login is over, or how the last account went; `None` while this
    /// phone is logged in.
    pub(super) ended: Option<Reason>,
    /// The devices that this phone has been, as far as a server may still
    /// count on them; the latest is at the end. A login of this phone does
    /// not take the account over from one of these.
    pub(super) devices: Vec<DeviceId>,
    /// The key of a key identity that is still to be deleted: the user has
    /// logged out, or it has come with a login that is not complete.
    pub(super) forget_key: Option<KeyToForget>,
}

/// A key in the secure storage that is to go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KeyToForget {
    /// Whose it is; `None` when nobody could tell any more, and any key goes.
    pub(super) user_id: Option<UserId>,
}

/// The account on this phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Entry {
    /// Its server.
    pub(super) server: ServerAddress,
    pub(super) user_id: UserId,
    /// Where its archive is.
    pub(super) archive: Slot,
    /// The device that this phone is, or was until the server ended its
    /// login; `None` once the user has logged out.
    pub(super) device: Option<DeviceEntry>,
    /// Those that it was before, the latest first, as long as `device` still
    /// has to take their keys over (`before`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) before: Vec<DeviceEntry>,
}

/// A device that this phone logged in as.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DeviceEntry {
    pub(super) id: DeviceId,
    /// Where its stores are.
    pub(super) stores: Slot,
    /// It is taking the account over from another phone, which has it until
    /// that is completed.
    pub(super) takeover: Option<PendingTakeover>,
    /// The user has asked the server to delete the account, and nobody knows
    /// yet whether it has.
    pub(super) deletion: Option<PendingDeletion>,
}

/// A takeover that is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct PendingTakeover {
    /// Whether messages of the account were here before the login. They stay
    /// when the takeover comes to nothing.
    pub(super) had_messages: bool,
    /// The server has said that the account is on no other phone. All that is
    /// missing is its word that the takeover is completed.
    #[serde(default)]
    pub(super) is_alone: bool,
}

/// A deletion of the account whose outcome is not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct PendingDeletion {
    /// Whether the messages are to stay here when the account is gone.
    pub(super) keep_messages: bool,
    /// When the user last asked for it.
    pub(super) asked_at: Timestamp,
}

/// What the file of a data directory says; `None` when it cannot be read.
/// Whoever changes the account holds this from the first look to the end.
///
/// A process has one for each directory: when the app is shown anew while the
/// one before it is still logging in, the new one has to wait, or it would
/// take the places of that login for left over.
pub(super) type Held = tokio::sync::Mutex<Option<AccountFile>>;

/// The one for `data_dir`, which is a canonical path.
pub(super) fn held(data_dir: PathBuf) -> Arc<Held> {
    static ALL: Mutex<BTreeMap<PathBuf, Weak<Held>>> = Mutex::new(BTreeMap::new());

    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|_, held| held.strong_count() > 0);
    let known = all.get(&data_dir).and_then(Weak::upgrade);
    known.unwrap_or_else(|| {
        let held = Arc::default();
        all.insert(data_dir, Arc::downgrade(&held));
        held
    })
}

impl AccountFile {
    /// Reads the file. Fails with what is wrong with it.
    pub(super) fn from_json(bytes: &[u8]) -> Result<Self, Reason> {
        let value: Value = serde_json::from_slice(bytes).map_err(|_| Reason::ArchiveDamaged)?;
        match value["v"].as_u64() {
            Some(VERSION) => serde_json::from_value(value).map_err(|_| Reason::ArchiveDamaged),
            Some(newer) if newer > VERSION => Err(Reason::ArchiveTooNew),
            _ => Err(Reason::ArchiveDamaged),
        }
    }

    pub(super) fn to_json(&self) -> Vec<u8> {
        #[derive(Serialize)]
        struct Written<'a> {
            v: u64,
            #[serde(flatten)]
            file: &'a AccountFile,
        }
        let written = Written { v: VERSION, file: self };
        serde_json::to_vec_pretty(&written).expect("JSON")
    }

    /// This phone is about to become `device`.
    pub(super) fn remember(&mut self, device: &DeviceId) {
        self.forget(device);
        self.devices.push(device.clone());
        let over = self.devices.len().saturating_sub(REMEMBERED);
        self.devices.drain(..over);
    }

    /// The server does not have `device` any more.
    pub(super) fn forget(&mut self, device: &DeviceId) {
        self.devices.retain(|known| known != device);
    }

    /// The device of the account.
    pub(super) fn device_mut(&mut self) -> Option<&mut DeviceEntry> {
        self.account.as_mut()?.device.as_mut()
    }

    /// The takeover that this phone is at.
    pub(super) fn takeover(&self) -> Option<PendingTakeover> {
        self.account.as_ref()?.device.as_ref()?.takeover
    }

    /// The deletion of the account that the server may have done.
    pub(super) fn deletion(&self) -> Option<PendingDeletion> {
        self.account.as_ref()?.device.as_ref()?.deletion
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn file() -> AccountFile {
        AccountFile {
            account: Some(Entry {
                server: ServerAddress {
                    name: "chat.example.org".to_owned(),
                    url: "https://matrix.example.org".to_owned(),
                },
                user_id: UserId::new("@alice:chat.example.org"),
                archive: Slot::parse("00112233445566ff").unwrap(),
                device: Some(DeviceEntry {
                    id: DeviceId::new("ABCDEFGH"),
                    stores: Slot::parse("8899aabbccddeeff").unwrap(),
                    takeover: Some(PendingTakeover {
                        had_messages: true,
                        is_alone: false,
                    }),
                    deletion: Some(PendingDeletion {
                        keep_messages: true,
                        asked_at: Timestamp::from_millis(1_766_545_200_000),
                    }),
                }),
                before: vec![DeviceEntry {
                    id: DeviceId::new("BEFORE"),
                    stores: Slot::parse("0123456789abcdef").unwrap(),
                    takeover: None,
                    deletion: None,
                }],
            }),
            ended: None,
            devices: vec![DeviceId::new("ABCDEFGH")],
            forget_key: None,
        }
    }

    /// The form of the file: apps that are out there read it.
    #[test]
    fn has_a_fixed_form() {
        let written = json!({
            "v": 1,
            "account": {
                "server": { "name": "chat.example.org", "url": "https://matrix.example.org" },
                "user_id": "@alice:chat.example.org",
                "archive": "00112233445566ff",
                "device": {
                    "id": "ABCDEFGH",
                    "stores": "8899aabbccddeeff",
                    "takeover": { "had_messages": true, "is_alone": false },
                    "deletion": { "keep_messages": true, "asked_at": 1_766_545_200_000_i64 },
                },
                "before": [
                    { "id": "BEFORE", "stores": "0123456789abcdef", "takeover": null, "deletion": null },
                ],
            },
            "ended": null,
            "devices": ["ABCDEFGH"],
            "forget_key": null,
        });
        assert_eq!(serde_json::from_slice::<Value>(&file().to_json()).unwrap(), written);
        assert_eq!(AccountFile::from_json(&file().to_json()), Ok(file()));

        for user_id in [None, Some("@k:example.org")] {
            let logged_out = AccountFile {
                forget_key: Some(KeyToForget {
                    user_id: user_id.map(UserId::new),
                }),
                ..AccountFile::default()
            };
            let written = json!({
                "v": 1, "account": null, "ended": null, "devices": [], "forget_key": { "user_id": user_id },
            });
            assert_eq!(serde_json::from_slice::<Value>(&logged_out.to_json()).unwrap(), written);
        }

        for (reason, name) in [
            (Reason::LoggedOut, "logged_out"),
            (Reason::LogInAgain, "log_in_again"),
            (Reason::DeviceGone, "device_gone"),
            (Reason::AccountStopped, "account_stopped"),
            (Reason::AccountDeleted, "account_deleted"),
            (Reason::AccountGone, "account_gone"),
            (Reason::TakeoverEnded, "takeover_ended"),
        ] {
            let ended = AccountFile {
                ended: Some(reason),
                ..AccountFile::default()
            };
            let written = json!({ "v": 1, "account": null, "ended": name, "devices": [], "forget_key": null });
            assert_eq!(serde_json::from_slice::<Value>(&ended.to_json()).unwrap(), written);
        }
    }

    #[test]
    fn a_newer_file_is_told_from_a_damaged_one() {
        let changed = |change: fn(&mut Value)| {
            let mut value = serde_json::from_slice(&file().to_json()).unwrap();
            change(&mut value);
            AccountFile::from_json(&serde_json::to_vec(&value).unwrap())
        };
        assert_eq!(changed(|_| {}), Ok(file()));
        assert_eq!(changed(|value| value["later"] = json!(1)), Ok(file()));
        assert_eq!(changed(|value| value["v"] = json!(2)), Err(Reason::ArchiveTooNew));
        assert_eq!(changed(|value| value["v"] = json!("1")), Err(Reason::ArchiveDamaged));
        assert_eq!(
            changed(|value| value["ended"] = json!("?")),
            Err(Reason::ArchiveDamaged)
        );
        // Nothing outside the directories for it is ever opened or removed.
        assert_eq!(
            changed(|value| value["account"]["archive"] = json!("../../secrets")),
            Err(Reason::ArchiveDamaged)
        );
        assert_eq!(AccountFile::from_json(b"{\"v\": 1"), Err(Reason::ArchiveDamaged));
        assert_eq!(AccountFile::from_json(b""), Err(Reason::ArchiveDamaged));
    }

    /// The app from before did not know of deletions, nor of earlier logins.
    #[test]
    fn an_older_file_is_read() {
        let mut value: Value = serde_json::from_slice(&file().to_json()).unwrap();
        let account = value["account"].as_object_mut().unwrap();
        assert!(account.remove("before").is_some());
        let device = account["device"].as_object_mut().unwrap();
        assert!(device.remove("deletion").is_some());
        assert!(device["takeover"].as_object_mut().unwrap().remove("is_alone").is_some());
        let read = AccountFile::from_json(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!((read.deletion(), read.takeover()), (None, file().takeover()));
        assert_eq!(read.account.unwrap().before, Vec::new());
    }

    #[test]
    fn the_latest_devices_are_remembered() {
        let mut file = AccountFile::default();
        let device = |n: usize| DeviceId::new(format!("D{n}"));
        for n in 0..30 {
            file.remember(&device(n));
        }
        assert_eq!(file.devices, (10..30).map(device).collect::<Vec<_>>());
        file.remember(&device(15));
        assert_eq!(file.devices.len(), REMEMBERED);
        assert_eq!(file.devices.last(), Some(&device(15)));
        file.forget(&device(15));
        assert_eq!(file.devices.len(), REMEMBERED - 1);
        assert_eq!(file.devices.last(), Some(&device(29)));
    }
}
