// SPDX-License-Identifier: AGPL-3.0-only

//! [`Rooms`]: how quiet each room is, and what of that the server does not
//! have yet. This asks neither the server nor the archive.
//!
//! Each room that is not to be heard of has a push rule on the server
//! ([`Quiet::rule`]). A community has one as well, for its space: nothing is
//! said there, but it stands for the choice of the user, which all channels
//! follow, and the next phone of the account learns it from there.
//!
//! What the user chooses on this phone counts at once. It is marked until a
//! sync shows that the server has it ([`Entry::by`]), and everything without
//! that mark is as the syncs say.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;
use usir_types::push::{PushRule, PushRuleKind};
use usir_types::{DeviceId, RoomId};

/// How the name of a rule of [`Quiet::All`] begins. The room follows.
const MUTED: &str = "org.usir.muted.";

/// What the user does not want to hear of in a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quiet {
    /// Everything except messages that mention them. Only a server that can
    /// read the messages finds these.
    ButMentions,
    /// Everything.
    All,
}

impl Quiet {
    /// The push rule for that. The server has rules of its own that tell the
    /// user of a mention: they come before those of a single room, and after
    /// the first ones of the app.
    pub(super) fn rule(self, room: &RoomId) -> PushRule {
        let (kind, id) = self.rule_name(room);
        let conditions = match self {
            Self::ButMentions => Vec::new(),
            Self::All => vec![json!({ "kind": "event_match", "key": "room_id", "pattern": room })],
        };
        PushRule {
            kind,
            id,
            conditions,
            actions: Vec::new(),
        }
    }

    pub(super) fn rule_name(self, room: &RoomId) -> (PushRuleKind, String) {
        match self {
            Self::ButMentions => (PushRuleKind::Room, room.to_string()),
            Self::All => (PushRuleKind::Override, format!("{MUTED}{room}")),
        }
    }

    /// Which room `rule` is for, and what it is; `None` for any other rule.
    fn of_rule(rule: &PushRule) -> Option<(RoomId, Self)> {
        let (room, quiet) = match rule.kind {
            PushRuleKind::Room => (&*rule.id, Self::ButMentions),
            PushRuleKind::Override => (rule.id.strip_prefix(MUTED)?, Self::All),
            PushRuleKind::Underride => return None,
        };
        rule.actions.is_empty().then(|| (RoomId::new(room), quiet))
    }
}

/// What this phone keeps of a room.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Entry {
    /// `None`: the user hears of everything there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) quiet: Option<Quiet>,
    /// Of the space of a community that is not muted: once it is, the user
    /// does not want to hear of mentions either. The server does not know.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) without_mentions: bool,
    /// What the room belongs to, as far as this phone has seen that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) of: Option<Of>,
    /// The device on which the user has chosen that, as long as the server
    /// may not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<DeviceId>,
}

/// What a room belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Of {
    /// It is a private chat.
    Chat,
    /// To the community with this space, or it is that.
    Community(RoomId),
}

impl Entry {
    /// Whether it says nothing that anybody has to know.
    fn is_over(&self) -> bool {
        self.quiet.is_none() && self.by.is_none() && !self.without_mentions
    }
}

/// See the module documentation.
#[derive(Clone, Debug)]
pub(super) struct Rooms {
    /// The device that this phone is.
    me: DeviceId,
    entries: BTreeMap<RoomId, Entry>,
    /// The rules that the server may have. Some may be gone by now.
    there: BTreeSet<(RoomId, Quiet)>,
    /// A sync has shown since this was made what the server has.
    has_compared: bool,
    /// What this phone has told the server last about a room since this was
    /// made. No more once the syncs have caught up with that.
    told: BTreeMap<RoomId, Told>,
}

#[derive(Clone, Copy, Debug)]
struct Told {
    quiet: Option<Quiet>,
    /// How many syncs had ended when the server answered; `None` before that.
    answered: Option<u64>,
}

/// What the server has to be told about a room.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Order {
    pub(super) room: RoomId,
    /// The rule to set first, if any.
    pub(super) set: Option<Quiet>,
    /// Those to remove after that.
    pub(super) remove: Vec<Quiet>,
}

impl Rooms {
    /// With what an archive has kept. Whatever the user chose before this
    /// login and the server never got does not count any more: the account
    /// may have been on another phone since.
    pub(super) fn new(me: DeviceId, mut entries: BTreeMap<RoomId, Entry>) -> Self {
        for entry in entries.values_mut() {
            entry.by.take_if(|by| *by != me);
        }
        entries.retain(|_, entry| !entry.is_over());
        Self {
            me,
            entries,
            there: BTreeSet::new(),
            has_compared: false,
            told: BTreeMap::new(),
        }
    }

    pub(super) fn entries(&self) -> &BTreeMap<RoomId, Entry> {
        &self.entries
    }

    pub(super) fn quiet(&self, room: &RoomId) -> Option<Quiet> {
        self.entries.get(room)?.quiet
    }

    /// The user mutes the private chat in `room`, or does not any more.
    pub(super) fn mute_chat(&mut self, room: &RoomId, is_muted: bool) {
        self.set(room, is_muted.then_some(Quiet::All)).of = Some(Of::Chat);
        self.tidy();
    }

    /// The user mutes the community `space`, or does not any more. Its
    /// channels follow with the next [`Self::follow`].
    pub(super) fn mute_community(&mut self, space: &RoomId, is_muted: bool, is_encrypted: bool) {
        let Entry {
            quiet: before,
            without_mentions,
            ..
        } = self.entries.get(space).cloned().unwrap_or_default();
        let quiet = match before {
            _ if !is_muted => None,
            None if is_encrypted || without_mentions => Some(Quiet::All),
            None => Some(Quiet::ButMentions),
            before => before,
        };
        let entry = self.set(space, quiet);
        entry.of = Some(Of::Community(space.clone()));
        entry.without_mentions = !is_muted && !is_encrypted && (without_mentions || before == Some(Quiet::All));
        self.tidy();
    }

    /// The user wants to hear when somebody mentions them in the community
    /// `space` while it is muted, or does not want that. This is for one whose
    /// messages the server can read.
    pub(super) fn hear_of_mentions(&mut self, space: &RoomId, wants_to: bool) {
        match self.quiet(space) {
            Some(_) => {
                let quiet = if wants_to { Quiet::ButMentions } else { Quiet::All };
                self.set(space, Some(quiet));
            }
            None => self.entry(space).without_mentions = !wants_to,
        }
        self.entry(space).of = Some(Of::Community(space.clone()));
        self.tidy();
    }

    /// The conversation in `room` is deleted.
    pub(super) fn chat_is_gone(&mut self, room: &RoomId) {
        if self.entries.contains_key(room) {
            self.set(room, None);
            self.tidy();
        }
    }

    /// The private chats that the user has muted on this phone.
    pub(super) fn muted_chats(&self) -> Vec<RoomId> {
        let chats = self.entries.iter().filter(|(_, entry)| entry.of == Some(Of::Chat));
        chats.map(|(room, _)| room.clone()).collect()
    }

    /// The communities of which this phone has seen that something is muted.
    pub(super) fn communities(&self) -> BTreeSet<RoomId> {
        let of = self.entries.values().filter_map(|entry| match &entry.of {
            Some(Of::Community(space)) => Some(space.clone()),
            Some(Of::Chat) | None => None,
        });
        of.collect()
    }

    /// The user is a member of the community `space`, which has its channels
    /// in these `rooms`: they are as quiet as it, and one that it has no more
    /// is not muted. With `None` they are not a member, so that nothing there
    /// is muted any more.
    ///
    /// Only what this phone has once seen as the user's goes like that. To a
    /// new one the communities come bit by bit, and at first it may take them
    /// for others.
    pub(super) fn follow(&mut self, space: &RoomId, rooms: Option<&BTreeSet<RoomId>>) {
        let of = Some(Of::Community(space.clone()));
        if let Some(rooms) = rooms {
            let quiet = self.quiet(space);
            for room in rooms.iter().chain([space]) {
                self.set(room, quiet).of.clone_from(&of);
            }
        }
        let is_there = |room: &RoomId| rooms.is_some_and(|rooms| room == space || rooms.contains(room));
        let all = self.entries.iter().filter(|(_, entry)| entry.of == of);
        let gone = all.map(|(room, _)| room).filter(|room| !is_there(room));
        for room in gone.cloned().collect::<Vec<_>>() {
            self.set(&room, None).without_mentions = false;
        }
        self.tidy();
    }

    /// The last sync has these `rules` of the account, and it was the one with
    /// the number `syncs` since this was made: 0 for one from before. Returns
    /// whether a room is another way with them than this phone thought.
    ///
    /// They count for what the user has chosen here once they say the same,
    /// and the sync has ended after the server had answered: the next one only
    /// begins now. An earlier one can say the same when the user has gone back
    /// and forth, and the next one then says what was in between.
    pub(super) fn take_over(&mut self, rules: &[PushRule], syncs: u64) -> bool {
        self.has_compared |= syncs > 0;
        let mut said = BTreeMap::new();
        for (room, quiet) in rules.iter().filter_map(Quiet::of_rule) {
            said.entry(room.clone())
                .and_modify(|said| *said = quiet.max(*said))
                .or_insert(quiet);
            self.there.insert((room, quiet));
        }
        let rooms: BTreeSet<RoomId> = said.keys().chain(self.entries.keys()).cloned().collect();
        let mut has_news = false;
        for room in rooms {
            let quiet = said.get(&room).copied();
            let has_caught_up = match self.told.get(&room) {
                Some(told) => told.quiet == quiet && told.answered.is_some_and(|before| syncs > before),
                None => syncs > 0,
            };
            let entry = self.entry(&room);
            if entry.by.is_none() {
                has_news |= entry.quiet != quiet;
                entry.quiet = quiet;
                entry.without_mentions &= quiet.is_none();
            } else if has_caught_up && entry.quiet == quiet {
                entry.by = None;
                self.told.remove(&room);
            }
        }
        self.tidy();
        has_news
    }

    /// Whether the next sync is worth a look even if no rule is another one.
    pub(super) fn wait_for_a_sync(&self) -> bool {
        !self.has_compared || self.entries.values().any(|entry| entry.by.is_some())
    }

    /// Whether the server has to be told something that it did not have to be
    /// told when this was as `before`.
    pub(super) fn say_more_than(&self, before: &Self) -> bool {
        let is_new = |(room, entry): (&RoomId, &Entry)| {
            let was = before.entries.get(room);
            entry.by.is_some() && was.is_none_or(|was| was.by.is_none() || was.quiet != entry.quiet)
        };
        self.has_compared && (!before.has_compared || self.entries.iter().any(is_new))
    }

    /// What the server has to be told next: about a community first, and about
    /// its channels after that. What has failed comes last. `None` when it
    /// knows, or has answered to all, and before a sync has shown what it has.
    pub(super) fn next_order(&mut self) -> Option<Order> {
        if !self.has_compared {
            return None;
        }
        let open = self.entries.iter().filter_map(|(room, entry)| {
            let has_failed = match self.told.get(room) {
                _ if entry.by.is_none() => return None,
                Some(told) if told.answered.is_some() && told.quiet == entry.quiet => return None,
                told => told.is_some_and(|told| told.answered.is_none()),
            };
            let is_channel = matches!(&entry.of, Some(Of::Community(space)) if space != room);
            Some(((has_failed, is_channel), room, entry))
        });
        let (_, room, entry) = open.min_by_key(|(rank, ..)| *rank)?;
        let (room, set) = (room.clone(), entry.quiet);
        let told = Told {
            quiet: set,
            answered: None,
        };
        self.told.insert(room.clone(), told);
        self.there.extend(set.map(|quiet| (room.clone(), quiet)));
        let all = [Quiet::ButMentions, Quiet::All].into_iter();
        let remove = all.filter(|quiet| Some(*quiet) != set && self.there.contains(&(room.clone(), *quiet)));
        let remove = remove.collect();
        Some(Order { room, set, remove })
    }

    /// The server has done what `order` says, or refuses it for good. That is
    /// not tried again before the app is opened the next time. `syncs` have
    /// ended until now, since this was made.
    pub(super) fn answered(&mut self, order: &Order, syncs: u64) {
        let told = Told {
            quiet: order.set,
            answered: Some(syncs),
        };
        self.told.insert(order.room.clone(), told);
        for quiet in &order.remove {
            self.there.remove(&(order.room.clone(), *quiet));
        }
    }

    fn entry(&mut self, room: &RoomId) -> &mut Entry {
        self.entries.entry(room.clone()).or_default()
    }

    /// From now on `room` is like that, whatever the server says.
    fn set(&mut self, room: &RoomId, quiet: Option<Quiet>) -> &mut Entry {
        let entry = self.entries.entry(room.clone()).or_default();
        if entry.quiet != quiet {
            entry.quiet = quiet;
            entry.by = Some(self.me.clone());
        }
        entry
    }

    fn tidy(&mut self) {
        self.entries.retain(|_, entry| !entry.is_over());
    }
}

#[cfg(test)]
mod tests {
    use std::ops::{Deref, DerefMut};

    use usir_testkit::platform::SeededRng;
    use usir_types::Rng;

    use super::*;

    const ME: &str = "THIS_PHONE";

    fn room(name: &str) -> RoomId {
        RoomId::new(format!("!{name}:hs1.usir.test"))
    }

    /// The app with these rooms, which has just been opened.
    struct Phone {
        rooms: Rooms,
        /// How many syncs have ended.
        syncs: u64,
    }

    fn phone(kept: &BTreeMap<RoomId, Entry>) -> Phone {
        Phone {
            rooms: Rooms::new(DeviceId::new(ME), kept.clone()),
            syncs: 0,
        }
    }

    impl Deref for Phone {
        type Target = Rooms;

        fn deref(&self) -> &Rooms {
            &self.rooms
        }
    }

    impl DerefMut for Phone {
        fn deref_mut(&mut self) -> &mut Rooms {
            &mut self.rooms
        }
    }

    /// Nothing is quiet, neither here nor on the server.
    fn silence_nowhere() -> (Phone, Server) {
        let mut mine = phone(&BTreeMap::new());
        assert!(!mine.sync(&[]));
        (mine, Server::default())
    }

    fn channels(names: &[&str]) -> BTreeSet<RoomId> {
        names.iter().map(|name| room(name)).collect()
    }

    impl Phone {
        /// A sync ends and has these rules.
        fn sync(&mut self, rules: &[PushRule]) -> bool {
            self.syncs += 1;
            self.look(rules)
        }

        /// It looks at the last sync, which had these rules.
        fn look(&mut self, rules: &[PushRule]) -> bool {
            self.rooms.take_over(rules, self.syncs)
        }

        fn answered(&mut self, order: &Order) {
            self.rooms.answered(order, self.syncs);
        }

        /// How the rooms with these names are.
        fn are<const N: usize>(&self, names: [&str; N]) -> [Option<Quiet>; N] {
            names.map(|name| self.quiet(&room(name)))
        }

        /// The server gets everything that it has to be told, and `server` has it then.
        fn tell(&mut self, server: &mut Server) -> Vec<Order> {
            let mut orders = Vec::new();
            while let Some(order) = self.next_order() {
                server.take(&order);
                self.answered(&order);
                orders.push(order);
            }
            orders
        }
    }

    /// The rules on the server.
    #[derive(Clone, Default)]
    struct Server(BTreeSet<(RoomId, Quiet)>);

    impl Server {
        fn take(&mut self, order: &Order) {
            self.0.extend(order.set.map(|quiet| (order.room.clone(), quiet)));
            for quiet in &order.remove {
                self.0.remove(&(order.room.clone(), *quiet));
            }
        }

        fn rules(&self) -> Vec<PushRule> {
            self.0.iter().map(|(room, quiet)| quiet.rule(room)).collect()
        }

        fn quiet(&self, room: &RoomId) -> Option<Quiet> {
            let of_room = self.0.iter().filter(|(other, _)| other == room);
            of_room.map(|(_, quiet)| *quiet).max()
        }
    }

    fn order(name: &str, set: Option<Quiet>, remove: &[Quiet]) -> Order {
        let (room, remove) = (room(name), remove.to_vec());
        Order { room, set, remove }
    }

    use Quiet::{All, ButMentions};

    #[test]
    fn a_rule_says_what_it_is_for() {
        let garden = room("garden");
        for quiet in [ButMentions, All] {
            let rule = quiet.rule(&garden);
            rule.check().unwrap();
            assert_eq!((rule.kind, rule.id.clone()), quiet.rule_name(&garden));
            assert_eq!(Quiet::of_rule(&rule), Some((garden.clone(), quiet)));
            // One that makes the phone ring.
            let loud = PushRule {
                actions: vec![json!("notify")],
                ..rule
            };
            assert_eq!(Quiet::of_rule(&loud), None);
        }
        let of_others = PushRule {
            kind: PushRuleKind::Underride,
            id: "org.usir.dm.nudge".to_owned(),
            conditions: Vec::new(),
            actions: Vec::new(),
        };
        assert_eq!(Quiet::of_rule(&of_others), None);
        let kind = PushRuleKind::Override;
        assert_eq!(Quiet::of_rule(&PushRule { kind, ..of_others }), None);
    }

    #[test]
    fn a_choice_counts_until_a_sync_shows_it_and_then_the_syncs_do() {
        let (mut mine, mut server) = silence_nowhere();
        mine.mute_chat(&room("chat"), true);
        assert_eq!(mine.are(["chat"]), [Some(All)]);
        // This one says how it was before.
        assert!(!mine.sync(&[]));
        assert_eq!(mine.tell(&mut server), [order("chat", Some(All), &[])]);
        assert!(!mine.sync(&[]));
        assert_eq!(mine.are(["chat"]), [Some(All)]);
        assert!(!mine.sync(&server.rules()));

        // Another device of the account takes it back, and the user mutes it
        // here again.
        assert!(mine.sync(&[]));
        assert_eq!((mine.are(["chat"]), mine.entries().len()), ([None], 0));
        server.0.clear();
        mine.mute_chat(&room("chat"), true);
        assert_eq!(mine.tell(&mut server), [order("chat", Some(All), &[])]);
        assert!(!mine.sync(&server.rules()));
        mine.mute_chat(&room("chat"), false);
        assert_eq!(mine.tell(&mut server), [order("chat", None, &[All])]);
        assert!(!mine.sync(&server.rules()));
        assert_eq!((mine.entries().len(), server.0.len()), (0, 0));
    }

    /// The next sync can only bring what the user has chosen last once one has
    /// ended after the answer of the server.
    #[test]
    fn a_sync_from_before_the_answer_settles_nothing() {
        let (mut mine, mut server) = silence_nowhere();
        mine.mute_chat(&room("chat"), true);
        mine.tell(&mut server);
        let in_between = server.rules();
        mine.mute_chat(&room("chat"), false);
        let order = mine.next_order().unwrap();
        server.take(&order);
        // The last one says by chance what the user wants now. The one that is
        // on its way does not.
        assert!(!mine.look(&[]));
        mine.answered(&order);
        assert!(!mine.look(&[]));
        assert!(mine.wait_for_a_sync());
        assert!(!mine.sync(&in_between));
        assert_eq!(mine.are(["chat"]), [None]);
        assert!(!mine.sync(&server.rules()));
        assert!(!mine.wait_for_a_sync());

        // Another device of the account has the last word after that.
        assert!(mine.sync(&in_between));
        assert_eq!(mine.are(["chat"]), [Some(All)]);
    }

    #[test]
    fn the_server_is_only_told_when_there_is_something_new_to_say() {
        let mut mine = phone(&BTreeMap::new());
        let more = |phone: &mut Phone, change: &dyn Fn(&mut Phone)| {
            let before = phone.rooms.clone();
            change(phone);
            phone.say_more_than(&before)
        };
        // Not before a sync shows what it has.
        assert!(!more(&mut mine, &|mine| mine.mute_chat(&room("chat"), true)));
        assert!(more(&mut mine, &|mine| _ = mine.sync(&[])));
        assert!(!more(&mut mine, &|mine| _ = mine.sync(&[])));
        assert!(!more(&mut mine, &|mine| mine.mute_chat(&room("chat"), true)));
        assert!(more(&mut mine, &|mine| mine.mute_chat(&room("chat"), false)));
        assert!(more(&mut mine, &|mine| mine.mute_chat(&room("other"), true)));
        let rules = [All.rule(&room("other"))];
        assert!(!more(&mut mine, &|mine| _ = mine.sync(&rules)));
        assert_eq!(mine.next_order(), None);
        assert!(more(&mut mine, &|mine| mine.chat_is_gone(&room("other"))));
    }

    #[test]
    fn what_the_server_has_need_not_be_written_after_a_restart() {
        let (mut mine, mut server) = silence_nowhere();
        mine.mute_chat(&room("chat"), true);
        mine.tell(&mut server);

        let mut mine = phone(mine.entries());
        // As the last sync before the end had it. The user could have gone
        // back and forth since.
        assert!(!mine.look(&server.rules()));
        assert!(mine.entries()[&room("chat")].by.is_some());
        assert_eq!(mine.next_order(), None);
        assert!(!mine.sync(&server.rules()));
        assert_eq!(mine.next_order(), None);
        assert_eq!(mine.are(["chat"]), [Some(All)]);
    }

    #[test]
    fn a_choice_from_another_login_does_not_count_any_more() {
        let mut before = Rooms::new(DeviceId::new("BEFORE"), BTreeMap::new());
        before.mute_chat(&room("chat"), true);
        let mut mine = phone(before.entries());
        assert_eq!((mine.are(["chat"]), mine.next_order()), ([Some(All)], None));
        assert!(mine.look(&[]));
        assert_eq!(mine.entries().len(), 0);
    }

    #[test]
    fn the_channels_are_as_quiet_as_their_community() {
        let (mut mine, mut server) = silence_nowhere();
        let space = room("space");
        // Nothing of it is muted.
        mine.follow(&space, Some(&channels(&["a", "b"])));
        assert_eq!(mine.entries().len(), 0);

        mine.mute_community(&space, true, false);
        mine.follow(&space, Some(&channels(&["a", "b"])));
        let set = |name| order(name, Some(ButMentions), &[]);
        assert_eq!(mine.tell(&mut server), [set("space"), set("a"), set("b")]);
        assert!(!mine.sync(&server.rules()));
        // One is new, and one is not there any more.
        mine.follow(&space, Some(&channels(&["b", "new"])));
        assert_eq!(
            mine.are(["a", "b", "new"]),
            [None, Some(ButMentions), Some(ButMentions)]
        );
        assert_eq!(mine.tell(&mut server), [order("a", None, &[ButMentions]), set("new")]);

        // Nothing at all, and then everything again.
        let rest = channels(&["b", "new"]);
        mine.hear_of_mentions(&space, false);
        mine.follow(&space, Some(&rest));
        let orders = mine.tell(&mut server);
        assert_eq!(orders[0], order("space", Some(All), &[ButMentions]));
        assert_eq!((orders.len(), mine.are(["b", "new"])), (3, [Some(All); 2]));
        mine.mute_community(&space, false, false);
        mine.follow(&space, Some(&rest));
        assert_eq!(mine.tell(&mut server).len(), 3);
        assert_eq!(server.0.len(), 0);

        // The choice about mentions stays.
        assert!(!mine.sync(&server.rules()));
        assert_eq!(mine.entries().len(), 1);
        mine.mute_community(&space, true, false);
        assert_eq!(mine.are(["space"]), [Some(All)]);
        mine.hear_of_mentions(&space, true);
        assert_eq!(mine.are(["space"]), [Some(ButMentions)]);
        mine.mute_community(&space, false, false);
        mine.hear_of_mentions(&space, false);
        mine.hear_of_mentions(&space, true);
        mine.mute_community(&space, true, false);
        assert_eq!(mine.are(["space"]), [Some(ButMentions)]);
    }

    #[test]
    fn an_encrypted_community_has_no_choice_about_mentions() {
        let (mut mine, space) = (phone(&BTreeMap::new()), room("space"));
        for _ in 0..2 {
            mine.mute_community(&space, true, true);
            assert_eq!(mine.are(["space"]), [Some(All)]);
            mine.mute_community(&space, false, true);
        }
        assert!(!mine.sync(&[]));
        assert_eq!(mine.entries().len(), 0);
        // It was open when the user muted it.
        mine.mute_community(&space, true, false);
        mine.mute_community(&space, true, true);
        assert_eq!(mine.are(["space"]), [Some(ButMentions)]);
    }

    #[test]
    fn one_that_fails_does_not_hold_up_the_others() {
        let ((mut mine, _), space) = (silence_nowhere(), room("space"));
        mine.mute_community(&space, true, true);
        mine.follow(&space, Some(&channels(&["a", "b"])));
        let orders = [(); 4].map(|()| mine.next_order().unwrap());
        assert_eq!(orders.map(|order| order.room), ["space", "a", "b", "space"].map(room));
        // The user has changed their mind.
        mine.mute_community(&space, false, true);
        mine.answered(&order("space", Some(All), &[]));
        assert_eq!(mine.next_order(), Some(order("space", None, &[All])));
    }

    #[test]
    fn nothing_stays_muted_where_the_user_is_not() {
        let (mut mine, mut server) = silence_nowhere();
        let space = room("space");
        mine.mute_community(&space, true, true);
        mine.follow(&space, Some(&channels(&["a"])));
        mine.mute_chat(&room("chat"), true);
        mine.mute_chat(&room("other"), true);
        mine.tell(&mut server);
        assert_eq!(mine.communities(), [space.clone()].into());
        assert_eq!(mine.muted_chats(), [room("chat"), room("other")]);
        mine.follow(&space, None);
        mine.chat_is_gone(&room("chat"));
        mine.chat_is_gone(&room("never_muted"));
        assert_eq!(mine.are(["space", "a", "chat", "other"]), [None, None, None, Some(All)]);
        mine.tell(&mut server);
        assert_eq!(server.0, [(room("other"), All)].into());
    }

    #[test]
    fn the_next_phone_learns_it_from_the_server() {
        let space = room("space");
        let rule = |name, quiet: Quiet| quiet.rule(&room(name));
        // The one before was closed when it had just begun to write this.
        let rules = [rule("space", ButMentions), rule("a", ButMentions), rule("chat", All)];
        let mut mine = phone(&BTreeMap::new());
        assert!(mine.sync(&rules));
        // At first it takes the community for one that the user has left.
        mine.follow(&space, None);
        assert_eq!(
            mine.are(["space", "a", "chat"]),
            rules.each_ref().map(|rule| Some(Quiet::of_rule(rule).unwrap().1))
        );
        mine.follow(&space, Some(&channels(&["a", "b"])));
        assert_eq!(mine.next_order(), Some(order("b", Some(ButMentions), &[])));

        // Or when it had just begun to take it back.
        let mut mine = phone(&BTreeMap::new());
        assert!(mine.sync(&[rule("a", All), rule("a", ButMentions)]));
        assert_eq!(mine.are(["a"]), [Some(All)]);
        mine.follow(&space, Some(&channels(&["a", "b"])));
        assert_eq!(mine.next_order(), Some(order("a", None, &[ButMentions, All])));
    }

    /// What the user does, the syncs, the answers of the server and restarts
    /// of the app come in any order. In the end the server has what the user
    /// has chosen last, and the phone knows that.
    #[test]
    fn the_last_choice_wins_whatever_comes_in_between() {
        for seed in 0..2_000 {
            settles(seed);
        }
    }

    fn settles(seed: u64) {
        let rng = SeededRng::new(seed);
        let below = |most: u8| {
            let mut byte = [0];
            rng.fill_bytes(&mut byte);
            byte[0] % most
        };
        let (space, chat, both) = (room("space"), room("chat"), channels(&["a", "b"]));
        let (mut mine, mut server) = (phone(&BTreeMap::new()), Server::default());
        // What the last sync has said, and the next one, which begins when that
        // has ended, and which the server can answer long before it is here.
        let (mut synced, mut on_the_way) = (Server::default(), None);
        let look = |mine: &mut Phone, synced: &Server| {
            if mine.look(&synced.rules()) {
                mine.follow(&space, Some(&both));
            }
        };
        let mut chosen = (None, None);
        for _ in 0..50 {
            match below(10) {
                0 => {
                    let is_muted = below(2) == 0;
                    mine.mute_chat(&chat, is_muted);
                    chosen.0 = is_muted.then_some(All);
                }
                1 => {
                    mine.mute_community(&space, below(2) == 0, false);
                    mine.follow(&space, Some(&both));
                    chosen.1 = mine.quiet(&space);
                }
                2 => {
                    mine.hear_of_mentions(&space, below(2) == 0);
                    mine.follow(&space, Some(&both));
                    chosen.1 = mine.quiet(&space);
                }
                3 => on_the_way = on_the_way.or_else(|| Some(server.clone())),
                4 if on_the_way.is_some() => {
                    synced = on_the_way.take().unwrap_or_default();
                    mine.syncs += 1;
                }
                5 | 6 => look(&mut mine, &synced),
                7 | 8 => {
                    let Some(order) = mine.next_order() else {
                        continue;
                    };
                    // Before the answer comes, which may get lost as well, the
                    // user may choose something else, and a sync may end.
                    server.take(&order);
                    if below(4) == 0 {
                        mine.mute_chat(&chat, chosen.0.is_none());
                        chosen.0 = if chosen.0.is_none() { Some(All) } else { None };
                    }
                    if below(4) == 0 {
                        synced = on_the_way.take().unwrap_or_else(|| server.clone());
                        mine.syncs += 1;
                        if below(2) == 0 {
                            look(&mut mine, &synced);
                        }
                    }
                    if below(4) > 0 {
                        mine.answered(&order);
                    }
                }
                9 if below(3) == 0 => {
                    mine = phone(mine.entries());
                    on_the_way = None;
                    look(&mut mine, &synced);
                }
                _ => {}
            }
            assert_eq!((mine.quiet(&chat), mine.quiet(&space)), chosen, "{seed}");
        }
        for _ in 0..3 {
            for synced in on_the_way.take().into_iter().chain([server.clone()]) {
                mine.syncs += 1;
                look(&mut mine, &synced);
                assert_eq!((mine.quiet(&chat), mine.quiet(&space)), chosen, "{seed}");
            }
            mine.tell(&mut server);
        }
        let of_channels = both.iter().map(|room| server.quiet(room)).collect::<Vec<_>>();
        assert_eq!((server.quiet(&chat), server.quiet(&space)), chosen, "{seed}");
        assert_eq!(of_channels, [chosen.1; 2], "{seed}");
        assert!(mine.entries().values().all(|entry| entry.by.is_none()), "{seed}");
    }
}
