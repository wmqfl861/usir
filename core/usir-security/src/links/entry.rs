// SPDX-License-Identifier: AGPL-3.0-only

//! What comes next for a link, by where it came into the app (links.md,
//! "入口").
//!
//! The same link may do different things: only a code that the user scanned
//! from a contact's own phone, on the page for that, says who the contact is,
//! because a server that lies can send a link too. [`Site::step`] decides it
//! from the text, the entry and this phone's account alone. It asks nobody;
//! what a [`Step`] still needs from a server is up to the caller.

use url::Url;
use usir_types::UserId;
use usir_types::identity::ScannedIdentity;

use super::{Link, LinkError, MigrationCode, OidcCallback, Site, named};

/// Where a link or QR code came into the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Scanned with the camera on the page for verifying a contact in person.
    InPersonScan,
    /// Scanned with the camera on the old phone's page for moving to a new
    /// one.
    MigrationScan,
    /// Scanned anywhere else, or found in a picture.
    Scan,
    /// Handed over by the system, or tapped in a chat or a profile.
    Opened,
    /// Pasted into a field.
    Paste,
}

/// What a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// A user link.
    User,
    /// A community link.
    Community,
    /// The code of a face-to-face migration.
    Migration,
    /// The hand-back of a third-party login.
    LoginCallback,
    /// None of U社's links.
    Other,
}

impl Link {
    /// Its kind.
    pub fn kind(&self) -> LinkKind {
        match self {
            Self::User { .. } => LinkKind::User,
            Self::Community { .. } => LinkKind::Community,
            Self::Migration(_) => LinkKind::Migration,
            Self::OidcCallback(_) => LinkKind::LoginCallback,
        }
    }
}

/// What comes next for a link that came in at an [`Entry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Open the profile of this user. It verifies nothing.
    Profile {
        /// The account.
        user_id: String,
        /// Its server.
        server_name: String,
        /// Ask before any request: the server is not the user's own, and
        /// would learn that somebody opened this very link, and on which
        /// server they are.
        ask_first: bool,
    },
    /// Show the preview of this community.
    Preview {
        /// Its server.
        server_name: String,
        /// Its space.
        space_id: String,
        /// As for [`Self::Profile`].
        ask_first: bool,
    },
    /// The contact in front of the user showed this code: once the account
    /// is the one the user came to verify, compare what the code names with
    /// what the servers show.
    VerifyInPerson {
        /// The account.
        user_id: UserId,
        /// What the code names, for
        /// [`IdentityProvider::verify_in_person`](usir_types::IdentityProvider::verify_in_person).
        scanned: ScannedIdentity,
    },
    /// The code of a new phone. It counts only if the account's server names
    /// the same phone as the one taking the account over.
    Migrate(MigrationCode),
    /// For the login that is under way with this `state`, if there is one.
    LoginCallback(OidcCallback),
    /// An address that is not ours: shown whole, `host` standing out, and
    /// opened in the browser when the user says so.
    Web {
        /// The address, `http` or `https`, as a browser reads it: what the
        /// app shows is what opens.
        url: String,
        /// The host in it, in ASCII.
        host: String,
    },
    /// It does nothing at this entry. A user is the user's own code there
    /// when it was [`Entry::InPersonScan`].
    NotHere(LinkKind),
}

impl Site<'_> {
    /// What comes next for `text`, which came in at `entry` on the phone of
    /// `own`, an account ID; `None` without an account. Never
    /// [`LinkError::NotAUsirLink`]: that is a step too.
    pub fn step(&self, text: &str, entry: Entry, own: Option<&str>) -> Result<Step, LinkError> {
        let link = match self.parse(text) {
            Err(LinkError::NotAUsirLink) => return Ok(foreign(text, entry)),
            link => link?,
        };
        let kind = link.kind();
        // Compared byte by byte: a server name has one form (account-id.md).
        let is_foreign = |server_name: &str| own.is_none_or(|own| server_of(own) != server_name);
        let step = match (entry, link) {
            (Entry::InPersonScan, Link::User { user_id, .. }) if own == Some(user_id.as_str()) => Step::NotHere(kind),
            (
                Entry::InPersonScan,
                Link::User {
                    user_id,
                    master_key,
                    current_key,
                },
            ) => Step::VerifyInPerson {
                user_id: UserId::new(user_id),
                scanned: named(&master_key, current_key.as_ref()),
            },
            (Entry::MigrationScan, Link::Migration(code)) => Step::Migrate(code),
            (Entry::Opened, Link::OidcCallback(callback)) => Step::LoginCallback(callback),
            (Entry::Scan | Entry::Opened | Entry::Paste, Link::User { user_id, .. }) => {
                let server_name = server_of(&user_id).to_owned();
                Step::Profile {
                    ask_first: is_foreign(&server_name),
                    server_name,
                    user_id,
                }
            }
            (Entry::Scan | Entry::Opened | Entry::Paste, Link::Community { server_name, space_id }) => Step::Preview {
                ask_first: is_foreign(&server_name),
                server_name,
                space_id,
            },
            _ => Step::NotHere(kind),
        };
        Ok(step)
    }
}

/// What comes next for a text that is none of our links. Only `http` and
/// `https` open anything, and not where one of our codes was to be scanned.
fn foreign(text: &str, entry: Entry) -> Step {
    let url = match entry {
        Entry::InPersonScan | Entry::MigrationScan => None,
        Entry::Scan | Entry::Opened | Entry::Paste => Url::parse(text).ok(),
    };
    match url {
        Some(url) if matches!(url.scheme(), "http" | "https") && url.has_host() => Step::Web {
            host: url.host_str().unwrap_or_default().to_owned(),
            url: url.into(),
        },
        _ => Step::NotHere(LinkKind::Other),
    }
}

fn server_of(user_id: &str) -> &str {
    user_id.split_once(':').map_or("", |(_, server_name)| server_name)
}

#[cfg(test)]
mod tests {
    use super::super::{MAX_LINK_BYTES, OidcOutcome};
    use super::*;

    const SITE: Site<'static> = Site {
        website_domain: "usir.example",
        link_scheme: "usir",
    };
    const OWN: &str = "@alice:hs1.usir.test";
    const BEN: &str = "@ben:hs1.usir.test";
    const KEY_USER: &str = "@kaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:hs2.usir.test";
    const ENTRIES: [Entry; 5] = [
        Entry::InPersonScan,
        Entry::MigrationScan,
        Entry::Scan,
        Entry::Opened,
        Entry::Paste,
    ];

    fn step(text: &str, entry: Entry) -> Result<Step, LinkError> {
        SITE.step(text, entry, Some(OWN))
    }

    fn user_link(user_id: &str) -> String {
        let current_key = super::super::is_key_identity(user_id).then_some([3; 32]);
        SITE.user_link(user_id, &[9; 32], current_key.as_ref()).unwrap()
    }

    fn profile(user_id: &str, ask_first: bool) -> Step {
        Step::Profile {
            user_id: user_id.to_owned(),
            server_name: server_of(user_id).to_owned(),
            ask_first,
        }
    }

    #[test]
    fn a_link_does_what_belongs_where_it_came_in() {
        let space_id = format!("!{}", "A".repeat(43));
        let code = MigrationCode::new(
            OWN,
            "ABCDEFGHIJKLMNOP",
            &[5; 32],
            &[7; 32],
            vec!["192.168.1.20:40123".parse().unwrap()],
        );
        let code = code.unwrap();
        let callback = OidcCallback {
            state: "A".repeat(43),
            outcome: OidcOutcome::Error("access_denied".to_owned()),
        };
        let in_person = |user_id: &str, current_key: Option<[u8; 32]>| Step::VerifyInPerson {
            user_id: UserId::new(user_id),
            scanned: named(&[9; 32], current_key.as_ref()),
        };
        let preview = Step::Preview {
            server_name: "hs2.usir.test".to_owned(),
            space_id: space_id.clone(),
            ask_first: true,
        };
        let web = Step::Web {
            url: "https://example.org/page".to_owned(),
            host: "example.org".to_owned(),
        };
        let oidc = format!("usir://oidc#state={}&error=access_denied", callback.state);
        // What does something where, and the kind it is everywhere else.
        let elsewhere = [Entry::Scan, Entry::Opened, Entry::Paste];
        for (text, kind, here) in [
            (
                user_link(BEN),
                LinkKind::User,
                vec![
                    (vec![Entry::InPersonScan], in_person(BEN, None)),
                    (elsewhere.to_vec(), profile(BEN, false)),
                ],
            ),
            (
                user_link(KEY_USER),
                LinkKind::User,
                vec![
                    (vec![Entry::InPersonScan], in_person(KEY_USER, Some([3; 32]))),
                    (elsewhere.to_vec(), profile(KEY_USER, true)),
                ],
            ),
            // The user's own code verifies nobody.
            (
                user_link(OWN),
                LinkKind::User,
                vec![(elsewhere.to_vec(), profile(OWN, false))],
            ),
            (
                SITE.community_link("hs2.usir.test", &space_id).unwrap(),
                LinkKind::Community,
                vec![(elsewhere.to_vec(), preview)],
            ),
            (
                SITE.migration_link(&code).to_string(),
                LinkKind::Migration,
                vec![(vec![Entry::MigrationScan], Step::Migrate(code))],
            ),
            (
                oidc,
                LinkKind::LoginCallback,
                vec![(vec![Entry::Opened], Step::LoginCallback(callback))],
            ),
            (
                "https://example.org/page".to_owned(),
                LinkKind::Other,
                vec![(elsewhere.to_vec(), web)],
            ),
            ("Good morning".to_owned(), LinkKind::Other, vec![]),
        ] {
            for entry in ENTRIES {
                let there = here.iter().find(|(entries, _)| entries.contains(&entry));
                let expected = there.map_or(Step::NotHere(kind), |(_, step)| step.clone());
                assert_eq!(step(&text, entry), Ok(expected), "{text} {entry:?}");
                // White space around it changes nothing.
                assert_eq!(step(&format!("\n {text}\t"), entry), step(&text, entry), "{text}");
            }
        }
    }

    #[test]
    fn another_server_than_ones_own_is_asked_only_when_the_user_agrees() {
        let link = user_link(BEN);
        for (own, ask_first) in [
            (Some("@alice:hs1.usir.test"), false),
            (Some("@alice:hs2.usir.test"), true),
            // Another port is another server, and so is a name that only
            // ends or begins like the other one.
            (Some("@alice:hs1.usir.test:8448"), true),
            (Some("@alice:usir.test"), true),
            (Some("@alice:hs1.usir.test.example"), true),
            (Some("alice"), true),
            // Nobody is logged in: whichever server is asked, it is new.
            (None, true),
        ] {
            assert_eq!(
                SITE.step(&link, Entry::Opened, own),
                Ok(profile(BEN, ask_first)),
                "{own:?}"
            );
        }
    }

    #[test]
    fn an_address_is_shown_as_the_browser_opens_it() {
        for (text, url, host) in [
            ("https://example.org", "https://example.org/", "example.org"),
            ("HTTP://Example.ORG:80/a b", "http://example.org/a%20b", "example.org"),
            // What looks like our website and is not.
            (
                "https://uѕir.example/u#x",
                "https://xn--uir-fhd.example/u#x",
                "xn--uir-fhd.example",
            ),
            (
                "https://usir.example@evil.example/u",
                "https://usir.example@evil.example/u",
                "evil.example",
            ),
            (
                "https://evil.example\\@usir.example/u",
                "https://evil.example/@usir.example/u",
                "evil.example",
            ),
            // Characters that would reorder what is on the screen.
            (
                "https://example.org/\u{202e}gpj.exe",
                "https://example.org/%E2%80%AEgpj.exe",
                "example.org",
            ),
            // Our website without encryption, or a page of it that is no link.
            ("http://usir.example/u#x", "http://usir.example/u#x", "usir.example"),
            ("https://usir.example/help", "https://usir.example/help", "usir.example"),
            ("http://0x7f.1/", "http://127.0.0.1/", "127.0.0.1"),
        ] {
            let web = Step::Web {
                url: url.to_owned(),
                host: host.to_owned(),
            };
            assert_eq!(step(text, Entry::Paste), Ok(web), "{text}");
        }
        for text in [
            "javascript:alert(1)",
            "intent://x#Intent;scheme=usir;end",
            "file:///etc/hosts",
            "data:text/html,x",
            "ftp://example.org/",
            "usir://x#y",
            "example.org",
            "https://",
            "https://exa mple.org/",
            "see https://example.org/",
            "",
        ] {
            for entry in ENTRIES {
                assert_eq!(
                    step(text, entry),
                    Ok(Step::NotHere(LinkKind::Other)),
                    "{text} {entry:?}"
                );
            }
        }
    }

    #[test]
    fn a_link_of_ours_that_is_not_right_does_nothing_anywhere() {
        let long = format!("https://example.org/{}", "a".repeat(MAX_LINK_BYTES));
        for (text, error) in [
            ("usir://u#", LinkError::Malformed),
            ("https://usir.example/c", LinkError::Malformed),
            ("usir://oidc#state=x", LinkError::Malformed),
            ("usir://m#1/x", LinkError::Malformed),
            ("usir://m#2/x", LinkError::UnsupportedVersion),
            (long.as_str(), LinkError::TooLong),
        ] {
            for entry in ENTRIES {
                assert_eq!(step(text, entry), Err(error), "{text:.40} {entry:?}");
            }
        }
    }
}
