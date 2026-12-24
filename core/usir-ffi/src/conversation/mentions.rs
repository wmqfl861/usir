// SPDX-License-Identifier: AGPL-3.0-only

//! Whom a text in a channel mentions. `m.mentions` of Matrix says who that is,
//! for whatever notifies them: their servers, or their phones where a server
//! cannot read it. Where in the text they are mentioned says the field
//! `org.usir.mentions` of C4 (`contracts/events/community/`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use usir_types::{UserId, UsirError};

use super::content::char_ends;
use crate::api::conversation::{Mention, MentionTarget};

const WHO: &str = "m.mentions";
const WHERE: &str = "org.usir.mentions";

/// How many places a text has at most.
const MAX_PLACES: usize = 100;

/// A mention in a text, as it is sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Entry {
    /// Where it begins, in UTF-16 code units.
    pub(super) start: u32,
    /// The position after its last code unit.
    pub(super) end: u32,
    #[serde(flatten)]
    pub(super) target: Target,
}

/// Whom it mentions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Target {
    /// A member.
    UserId(UserId),
    /// Everyone; always `true`.
    Room(bool),
}

impl Entry {
    /// A mention that the app wants. `account` says who a member is, by the
    /// handle that the app has for them.
    pub(super) fn of(mention: Mention, account: impl Fn(&str) -> Option<UserId>) -> Result<Self, UsirError> {
        let target = match mention.target {
            MentionTarget::Everyone => Some(Target::Room(true)),
            MentionTarget::Member { member_id } => account(&member_id).map(Target::UserId),
            // Nobody mentions themselves.
            MentionTarget::Me => None,
        };
        let target = target.ok_or_else(|| UsirError::invalid_input("nobody whom a text can mention"))?;
        let (start, end) = (mention.start, mention.end);
        Ok(Self { start, end, target })
    }

    /// The same for the app. `handle` gives the handle of a member.
    pub(super) fn show(self, handle: impl Fn(&UserId) -> String) -> Mention {
        let target = match self.target {
            Target::Room(_) => MentionTarget::Everyone,
            Target::UserId(user) => MentionTarget::Member {
                member_id: handle(&user),
            },
        };
        let (start, end) = (self.start, self.end);
        Mention { start, end, target }
    }
}

/// Whether a message mentions `user` by name.
pub(super) fn names(content: &Value, user: &UserId) -> bool {
    let users = content[WHO]["user_ids"].as_array();
    users.is_some_and(|users| users.iter().any(|named| named.as_str() == Some(user.as_str())))
}

/// Whether a message mentions everyone. Only one of the owner or an admin
/// does, whatever others write.
pub(super) fn names_everyone(content: &Value) -> bool {
    content[WHO]["room"] == true
}

/// Where `text` mentions whom, in its order. What does not fit the text, or
/// `m.mentions`, is left out: nobody was told of such a mention.
pub(super) fn read(content: &Value, text: &str) -> Vec<Entry> {
    let Some(places) = content[WHERE]["places"].as_array().filter(|places| !places.is_empty()) else {
        return Vec::new();
    };
    let ends = char_ends(text);
    let is_one = |entry: &Entry| {
        let is_named = match &entry.target {
            Target::UserId(user) => names(content, user),
            Target::Room(is_everyone) => *is_everyone && names_everyone(content),
        };
        is_named && entry.start < entry.end && ends.contains(&entry.start) && ends.contains(&entry.end)
    };
    let entries = places.iter().filter_map(|place| Entry::deserialize(place).ok());
    let mut entries: Vec<Entry> = entries.filter(is_one).collect();
    entries.sort_by_key(|entry| entry.start);
    let mut end = 0;
    entries.retain(|entry| {
        let follows = end <= entry.start;
        if follows {
            end = entry.end;
        }
        follows
    });
    entries.truncate(MAX_PLACES);
    entries
}

/// Puts the mentions of a text into its content. `account` says who a member
/// is, by the handle that the app has for them.
#[cfg_attr(not(test), expect(dead_code, reason = "used once messages are sent"))]
pub(super) fn write(
    content: &mut Map<String, Value>,
    mentions: Vec<Mention>,
    account: impl Fn(&str) -> Option<UserId>,
) -> Result<(), UsirError> {
    let entries = mentions.into_iter().map(|mention| Entry::of(mention, &account));
    let mut entries: Vec<Entry> = entries.collect::<Result<_, _>>()?;
    let (mut users, mut is_everyone) = (Vec::new(), false);
    for entry in &entries {
        match &entry.target {
            Target::Room(_) => is_everyone = true,
            Target::UserId(user) if !users.contains(user) => users.push(user.clone()),
            Target::UserId(_) => {}
        }
    }
    // Matrix wants it with every message: without it a server would look for
    // names in the text.
    let mut who = Map::new();
    if !users.is_empty() {
        who.insert("user_ids".to_owned(), json!(users));
    }
    if is_everyone {
        who.insert("room".to_owned(), true.into());
    }
    content.insert(WHO.to_owned(), who.into());
    if !entries.is_empty() {
        entries.truncate(MAX_PLACES);
        content.insert(WHERE.to_owned(), json!({ "v": 1, "places": entries }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::slice::from_ref;

    use super::*;

    fn user(name: &str) -> UserId {
        UserId::new(format!("@{name}:usir.test"))
    }

    fn at(start: u32, end: u32, target: Target) -> Entry {
        Entry { start, end, target }
    }

    fn mention(start: u32, end: u32, target: MentionTarget) -> Mention {
        Mention { start, end, target }
    }

    fn member(handle: &str) -> MentionTarget {
        MentionTarget::Member {
            member_id: handle.to_owned(),
        }
    }

    fn sent(mentions: Vec<Mention>) -> Result<Value, UsirError> {
        let mut content = Map::new();
        let account = |handle: &str| handle.strip_prefix('#').map(user);
        write(&mut content, mentions, account)?;
        Ok(content.into())
    }

    /// Both ways, so that this and the contract say the same.
    #[test]
    fn the_places_are_as_the_contract_has_them() {
        let schema = include_str!("../../../../contracts/events/community/field.org.usir.mentions.schema.json");
        let schema: Value = serde_json::from_str(schema).unwrap();
        let [ada, everyone] = &schema["examples"].as_array().unwrap()[..] else {
            panic!("a member and everyone");
        };
        assert_eq!(schema["properties"]["places"]["maxItems"], MAX_PLACES);
        let who = UserId::new("@u2abcdefghijklmno:hs2.usir.test");
        for (places, text, told) in [
            (ada, "@小波 你好，请问 @小波 在吗", json!({ "user_ids": [who] })),
            (everyone, "@所有人 开会", json!({ "room": true })),
        ] {
            let content = json!({ WHO: told, WHERE: places });
            let entries = read(&content, text);
            assert_eq!(entries.len(), places["places"].as_array().unwrap().len());
            let shown = entries.into_iter().map(|entry| entry.show(UserId::to_string));
            let mut again = Map::new();
            write(&mut again, shown.collect(), |handle| Some(UserId::new(handle))).unwrap();
            assert_eq!(Value::from(again), content);
        }
    }

    #[test]
    fn a_text_says_whom_it_mentions_and_where() {
        let content = sent(vec![
            mention(0, 4, member("#ada")),
            mention(5, 9, MentionTarget::Everyone),
            mention(10, 14, member("#ada")),
        ])
        .unwrap();
        let expected = json!({
            "m.mentions": { "user_ids": ["@ada:usir.test"], "room": true },
            "org.usir.mentions": { "v": 1, "places": [
                { "start": 0, "end": 4, "user_id": "@ada:usir.test" },
                { "start": 5, "end": 9, "room": true },
                { "start": 10, "end": 14, "user_id": "@ada:usir.test" },
            ] },
        });
        assert_eq!(content, expected);
        let ada = Target::UserId(user("ada"));
        assert_eq!(
            read(&content, "@Ada @all @Ada"),
            [at(0, 4, ada.clone()), at(5, 9, Target::Room(true)), at(10, 14, ada)]
        );
        assert!(names(&content, &user("ada")) && names_everyone(&content));
        assert!(!names(&content, &user("ben")));

        let nobody = sent(Vec::new()).unwrap();
        assert_eq!(nobody, json!({ "m.mentions": {} }));
        assert_eq!(read(&nobody, "@Ada"), []);
        assert!(sent(vec![mention(0, 4, member("who"))]).is_err());
        assert!(sent(vec![mention(0, 4, MentionTarget::Me)]).is_err());
    }

    #[test]
    fn what_does_not_fit_is_left_out() {
        let shown = |places: Value| {
            let content = json!({
                "m.mentions": { "user_ids": ["@ada:usir.test"] },
                "org.usir.mentions": { "v": 1, "places": places },
            });
            read(&content, "👍 @Ada!")
        };
        let ada = |start: u32, end: u32| json!({ "start": start, "end": end, "user_id": "@ada:usir.test" });
        let there = at(3, 7, Target::UserId(user("ada")));
        assert_eq!(shown(json!([ada(3, 7)])), from_ref(&there));
        for odd in [
            // Half a character, nothing, and beyond the end.
            ada(1, 7),
            ada(3, 3),
            ada(7, 3),
            ada(3, 9),
            json!({ "start": -1, "end": 7, "user_id": "@ada:usir.test" }),
            // Nobody told them.
            json!({ "start": 0, "end": 2, "user_id": "@ben:usir.test" }),
            json!({ "start": 0, "end": 2, "room": true }),
            json!({ "start": 0, "end": 2 }),
            json!("@ada:usir.test"),
            json!(null),
        ] {
            assert_eq!(shown(json!([odd, ada(3, 7)])), from_ref(&there), "{odd}");
        }
        assert_eq!(shown(json!({ "start": 3 })), []);
        // They come in the order of the text, and no two at one place.
        let (all, first) = (shown(json!([ada(7, 8), ada(5, 8), ada(3, 7)])), there);
        assert_eq!(all, [first, at(7, 8, Target::UserId(user("ada")))]);

        for (told, says) in [(false, true), (false, false), (true, false)] {
            let everyone = json!([{ "start": 0, "end": 1, "room": says }]);
            let places = json!({ "v": 1, "places": everyone });
            let content = json!({ "m.mentions": { "room": told }, "org.usir.mentions": places });
            assert_eq!(read(&content, "@all"), []);
            assert_eq!(names_everyone(&content), told);
        }
    }

    #[test]
    fn a_text_has_100_places_at_most() {
        let all: Vec<Mention> = (0..150)
            .map(|n| mention(n, n + 1, member(&format!("#{}", n / 100))))
            .collect();
        let mut content = sent(all).unwrap();
        let told = content[WHO]["user_ids"].as_array().unwrap();
        assert_eq!(told.len(), 2, "all of them are told");
        let places = content[WHERE]["places"].as_array_mut().unwrap();
        assert_eq!(places.len(), MAX_PLACES);
        places.extend((100..150).map(|n| json!({ "start": n, "end": n + 1, "user_id": user("1") })));
        let shown = read(&content, &"@".repeat(150));
        assert_eq!((shown.len(), shown[99].end), (MAX_PLACES, 100));
    }
}
