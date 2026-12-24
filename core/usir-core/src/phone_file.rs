// SPDX-License-Identifier: AGPL-3.0-only

//! [`PhoneFile`]: the settings that belong to this phone, whichever account is
//! on it: the language of the app, and its lock. They are there without an
//! account as well, and logging out keeps them.
//!
//! They are in `phone.json` in the app's data directory. What cannot be made
//! out there is as at first, each setting for itself: a language that only a
//! newer version of the app has does not open the lock.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, watch};
use usir_types::Result;

use crate::disk::{blocking, replace};

const FILE: &str = "phone.json";

/// The settings of this phone (C1 `Settings`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhoneSettings {
    /// The language of the app; `None` follows the phone.
    pub language: Option<Language>,
    /// Whether the app asks for the phone's screen lock when it opens.
    pub app_lock: bool,
}

/// The languages of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    /// Simplified Chinese.
    #[serde(rename = "zh-Hans")]
    ChineseSimplified,
    /// English.
    #[serde(rename = "en")]
    English,
}

impl PhoneSettings {
    fn from_json(bytes: &[u8]) -> Self {
        let file: Value = serde_json::from_slice(bytes).unwrap_or_default();
        Self {
            language: Language::deserialize(&file["language"]).ok(),
            app_lock: file["app_lock"].as_bool().unwrap_or_default(),
        }
    }

    fn to_json(self) -> Vec<u8> {
        let Self { language, app_lock } = self;
        json!({ "language": language, "app_lock": app_lock })
            .to_string()
            .into_bytes()
    }
}

/// See the module documentation.
pub struct PhoneFile {
    path: PathBuf,
    now: watch::Sender<PhoneSettings>,
    /// Held by whoever writes the file.
    writing: Mutex<()>,
}

impl PhoneFile {
    /// Reads the one in `data_dir`, which exists. Fails when the disk does.
    pub async fn open(data_dir: &Path) -> Result<Self> {
        let path = data_dir.join(FILE);
        let file = path.clone();
        let read = blocking("read the settings of the phone", move || match fs::read(file) {
            Ok(bytes) => Ok(PhoneSettings::from_json(&bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(PhoneSettings::default()),
            Err(e) => Err(e),
        });
        Ok(Self {
            path,
            now: watch::Sender::new(read.await?),
            writing: Mutex::default(),
        })
    }

    /// Follows the settings: how they are now, and every change.
    pub fn follow(&self) -> watch::Receiver<PhoneSettings> {
        self.now.subscribe()
    }

    /// Sets [`PhoneSettings::language`].
    pub async fn set_language(&self, language: Option<Language>) -> Result<()> {
        self.change(|settings| settings.language = language).await
    }

    /// Sets [`PhoneSettings::app_lock`].
    pub async fn set_app_lock(&self, app_lock: bool) -> Result<()> {
        self.change(|settings| settings.app_lock = app_lock).await
    }

    /// Nobody hears of a change before it is on the disk.
    async fn change(&self, change: impl FnOnce(&mut PhoneSettings)) -> Result<()> {
        let _writing = self.writing.lock().await;
        let mut settings = *self.now.borrow();
        change(&mut settings);
        let (path, bytes) = (self.path.clone(), settings.to_json());
        blocking("write the settings of the phone", move || replace(&path, &bytes)).await?;
        self.now.send_replace(settings);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    async fn read(dir: &Path) -> PhoneSettings {
        *PhoneFile::open(dir).await.unwrap().follow().borrow()
    }

    #[tokio::test]
    async fn the_settings_of_the_phone_stay() {
        let dir = tempdir().unwrap();
        assert_eq!(read(dir.path()).await, PhoneSettings::default());

        let file = PhoneFile::open(dir.path()).await.unwrap();
        let mut now = file.follow();
        file.set_language(Some(Language::ChineseSimplified)).await.unwrap();
        file.set_app_lock(true).await.unwrap();
        let both = PhoneSettings {
            language: Some(Language::ChineseSimplified),
            app_lock: true,
        };
        assert_eq!(*now.borrow_and_update(), both);
        assert_eq!(read(dir.path()).await, both);

        file.set_language(None).await.unwrap();
        let locked = PhoneSettings { language: None, ..both };
        assert_eq!(*now.borrow_and_update(), locked);
        assert_eq!(read(dir.path()).await, locked);
    }

    #[tokio::test]
    async fn changes_at_the_same_time_are_all_kept() {
        let dir = tempdir().unwrap();
        let file = PhoneFile::open(dir.path()).await.unwrap();
        let (language, app_lock) = tokio::join!(file.set_language(Some(Language::English)), file.set_app_lock(true));
        language.unwrap();
        app_lock.unwrap();
        let both = PhoneSettings {
            language: Some(Language::English),
            app_lock: true,
        };
        assert_eq!(read(dir.path()).await, both);
    }

    #[tokio::test]
    async fn what_cannot_be_made_out_is_as_at_first() {
        let dir = tempdir().unwrap();
        let locked = PhoneSettings {
            language: None,
            app_lock: true,
        };
        let english = PhoneSettings {
            language: Some(Language::English),
            app_lock: false,
        };
        for (file, expected) in [
            // From a newer version of the app.
            (r#"{ "language": "fr", "app_lock": true, "more": 1 }"#, locked),
            (r#"{ "language": "en", "app_lock": "on" }"#, english),
            (r#"{ "language": "en" }"#, english),
            ("{ \"language\": \"en\", ", PhoneSettings::default()),
            ("[1]", PhoneSettings::default()),
            ("", PhoneSettings::default()),
        ] {
            fs::write(dir.path().join(FILE), file).unwrap();
            assert_eq!(read(dir.path()).await, expected, "{file}");
        }
    }

    #[tokio::test]
    async fn a_change_that_is_not_written_does_not_count() {
        let dir = tempdir().unwrap();
        let file = PhoneFile::open(dir.path()).await.unwrap();
        // Something else is where the new file goes.
        fs::create_dir(dir.path().join("phone.new")).unwrap();
        assert!(file.set_app_lock(true).await.is_err());
        assert_eq!(*file.follow().borrow(), PhoneSettings::default());
        fs::remove_dir(dir.path().join("phone.new")).unwrap();
        file.set_app_lock(true).await.unwrap();
        assert!(file.follow().borrow().app_lock);
    }
}
