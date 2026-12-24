// SPDX-License-Identifier: AGPL-3.0-only

//! Updates of the Android app that people get from the website (WP9,
//! R08-15). A store updates its own app and lets none bring its updates
//! along. So all of this is behind the feature `website`, and without it the
//! crate has the same functions and nothing in them: that is what the apps of
//! the stores and the one for iPhones are built with.
//!
//! [`Updates::look`] reads the signed list of versions on the website
//! (`contracts/formats/android-release.md`), [`Updates::newer`] says what
//! came of it, [`Updates::download`] brings the package, and
//! [`Updates::package`] hands it out for the system to install, which asks
//! the user and takes only what is signed with the key of the app that is
//! there already (`app/android/app/src/website/`).
//!
//! Nobody but the project can offer an update: the list counts only with the
//! signature of the release key, and the package only when it is the one of
//! the list, to the byte. Whoever sits between the phone and the website, or
//! in the website itself, can keep an update from coming, and that is all.
//!
//! The website gets ordinary requests, with nothing in them about the
//! account, the phone or the version that is asking.

use std::collections::BTreeMap;

use usir_types::Timestamp;

#[cfg(feature = "website")]
mod download;
#[cfg(not(feature = "website"))]
mod elsewhere;
#[cfg(feature = "website")]
mod list;
#[cfg(feature = "website")]
mod website;

#[cfg(not(feature = "website"))]
pub use self::elsewhere::Updates;
#[cfg(feature = "website")]
pub use self::website::Updates;

/// The codes that only this crate answers with.
pub mod codes {
    /// What the website has is not by the project: the website is broken, or
    /// somebody stands between it and the phone.
    pub const LIST_REFUSED: &str = "USIR_UPDATE_LIST_REFUSED";
    /// What came is not the package of the list. It is gone again.
    pub const PACKAGE_REFUSED: &str = "USIR_UPDATE_PACKAGE_REFUSED";
}

/// The app that is asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Installed {
    /// Its version code.
    pub version_code: u64,
    /// The API level of the phone's Android.
    pub sdk: u32,
}

/// A newer version of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    /// The name of the version.
    pub version_name: String,
    /// What is new, by language tag: plain text, one item to a line.
    /// `zh-Hans` and `en` are always there.
    pub notes: BTreeMap<String, String>,
    /// How big the package is.
    pub size: u64,
    /// When it was published.
    pub published_at: Timestamp,
    /// The app that is there is too old to go on: it asks for the update
    /// before anything else.
    pub mandatory: bool,
    /// The API level of Android that the new version needs, if the phone's is
    /// lower: it cannot be installed here.
    pub needs_sdk: Option<u32>,
}
