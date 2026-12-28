// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use serde_json::{Value, json};
use usir_media::State;
use usir_testkit::matrix::FileRequest::{Confirm, Declare, Release};
use usir_types::archive::{ConversationKind, ConversationRecord, Mutation};
use usir_types::media::MediaUse;
use usir_types::{
    Archive, Clock, ConversationId, ErrorKind, EventId, MatrixGateway, MessageId, NetworkState, ServerApi, Uploads,
};

use crate::phone::{Phone, now};
use crate::uploads::{SIZES, parse};

const SECOND: Duration = Duration::from_secs(1);
const HOUR: Duration = Duration::from_secs(60 * 60);

impl Phone {
    /// The event of the message, which says this now, is on the server.
    fn sends_event(&mut self, says: &Value) -> EventId {
        let sends = self.client.send_message(&self.room, "m.room.message", says.clone());
        self.pool.run_until(sends).unwrap()
    }

    /// The archive hears that `event` is that of `message`.
    fn hears_of_event(&mut self, message: &MessageId, says: Value, event: &EventId) {
        let mut record = self.record(message, says);
        record.event_id = Some(event.clone());
        self.commit(Mutation::PutMessage(record));
        self.settle();
    }

    /// A message of the user is out, which says this now.
    pub fn has_sent(&mut self, message: &MessageId, says: Value) -> EventId {
        let event = self.sends_event(&says);
        self.hears_of_event(message, says, &event);
        event
    }

    /// The events that the phone has named for files since the last look, and
    /// how many files it has let go.
    fn told(&self) -> (Vec<EventId>, usize) {
        let requests = self.requests();
        let shown = requests.iter().filter_map(|request| match request {
            Confirm(_, event) => event.clone(),
            _ => None,
        });
        let released = requests.iter().filter(|request| matches!(request, Release(_)));
        (shown.collect(), released.count())
    }

    /// How many notes and records there are about files that the server has to
    /// hear about.
    pub fn left(&self) -> usize {
        let files = now(self.archive.noted_files("media")).unwrap();
        files.len() + now(self.archive.records("media", "")).unwrap().len()
    }

    /// Everything happens in a direct chat from now on, in the same room.
    /// Gives the channel in which it did before.
    fn turns_to_a_direct_chat(&mut self) -> ConversationId {
        let channel = std::mem::replace(&mut self.chat, ConversationId::of_direct_chat(&self.room));
        self.used_for = MediaUse::DirectChat;
        self.commit(Mutation::PutConversation(ConversationRecord {
            id: self.chat.clone(),
            kind: ConversationKind::Direct,
            room_id: Some(self.room.clone()),
            last_activity: self.clock.now(),
            data: json!({}),
        }));
        channel
    }

    /// Whether the server still has both files of an image.
    fn has_both(&self, says: &Value) -> bool {
        let uris = [&says["file"], &says["info"]["thumbnail_file"]].map(|file| &file["url"]);
        uris.iter().all(|uri| self.server.file_at(&parse(uri)).is_some())
    }
}

/// For both files of one image.
fn twice(event: &EventId) -> Vec<EventId> {
    times(2, event)
}

fn times(times: usize, event: &EventId) -> Vec<EventId> {
    vec![event.clone(); times]
}

const NOTHING: (Vec<EventId>, usize) = (Vec::new(), 0);

#[test]
fn a_file_stays_once_its_message_is_out() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let says = phone.uploads(&image, true);
    let event = phone.sends_event(&says);
    assert_eq!((phone.told(), phone.left()), (NOTHING, 2));
    phone.hears_of_event(&image, says.clone(), &event);
    assert_eq!((phone.told(), phone.left()), ((twice(&event), 0), 0));
    phone.wait(48 * HOUR);
    assert!(phone.has_both(&says));
    // Nothing more is to be said, also after the app begins anew.
    phone.restart();
    phone.settle();
    assert_eq!(phone.told(), NOTHING);
    assert_eq!(phone.used(), SIZES.iter().sum::<usize>() as u64);
}

/// The user takes a wrong picture back at once. The server hears that until it
/// answers.
#[test]
fn the_files_of_a_deleted_event_go() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let says = phone.uploads(&image, true);
    let event = phone.sends_event(&says);
    phone.pool.run_until(phone.client.redact(&phone.room, &event)).unwrap();
    phone.modules.lose_answer_after(2);
    phone.hears_of_event(&image, says.clone(), &event);
    assert_eq!((phone.told(), phone.left()), ((twice(&event), 2), 1));
    assert_eq!((phone.has_both(&says), phone.used()), (false, 0));
    phone.wait(SECOND);
    assert_eq!((phone.told(), phone.left()), ((times(0, &event), 1), 0));
}

#[test]
fn without_a_network_nobody_is_told() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let says = phone.uploads(&image, true);
    let event = phone.sends_event(&says);
    phone.network.set(NetworkState::Offline);
    phone.hears_of_event(&image, says.clone(), &event);
    phone.wait(2 * HOUR);
    // The app ends, and begins anew where there is still none.
    phone.restart();
    phone.wait(2 * HOUR);
    assert_eq!((phone.told(), phone.left()), (NOTHING, 2));
    phone.network.set(NetworkState::Cellular);
    phone.settle();
    assert_eq!((phone.told(), phone.left()), ((twice(&event), 0), 0));
    phone.wait(48 * HOUR);
    assert!(phone.has_both(&says));
}

#[test]
fn what_was_not_heard_is_told_again() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let says = phone.uploads(&image, true);
    let event = phone.sends_event(&says);
    phone.modules.set_reachable(false);
    phone.hears_of_event(&image, says, &event);
    assert_eq!(phone.told(), (twice(&event), 0));
    for wait in [1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 600, 600].map(Duration::from_secs) {
        phone.wait(wait - Duration::from_millis(1));
        assert_eq!(phone.told(), NOTHING, "{wait:?}");
        phone.wait(Duration::from_millis(1));
        assert_eq!(phone.told(), (twice(&event), 0), "{wait:?}");
    }
    // With another network, or one again, it does not wait any longer.
    for (network, times_told) in [
        (NetworkState::Cellular, 2),
        (NetworkState::Offline, 0),
        (NetworkState::Wifi, 2),
    ] {
        phone.network.set(network);
        phone.settle();
        assert_eq!(phone.told(), (times(times_told, &event), 0), "{network:?}");
    }
    phone.modules.set_reachable(true);
    phone.wait(SECOND);
    assert_eq!((phone.told(), phone.left()), ((twice(&event), 0), 0));
}

#[test]
fn one_that_was_not_heard_holds_up_no_other() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let says = phone.uploads(&image, true);
    let event = phone.sends_event(&says);
    phone.modules.set_reachable(false);
    let begun = phone.clock.now();
    phone.hears_of_event(&image, says.clone(), &event);
    (0..10).for_each(|_| phone.wait(SECOND));
    // At once, one second later, and two and four seconds after that.
    assert_eq!(phone.told(), (times(4 * 2, &event), 0));

    phone.modules.set_reachable(true);
    let image = phone.sends_image();
    let others = phone.uploads(&image, true);
    let other = phone.has_sent(&image, others.clone());
    assert_eq!((phone.told(), phone.left()), ((twice(&other), 0), 2));
    phone.modules.set_reachable(false);
    phone.wait(5 * SECOND);
    assert_eq!(phone.told(), (twice(&event), 0));

    // Until the server would not keep the files any longer.
    let day = 24 * HOUR - phone.clock.now().saturating_duration_since(begun);
    phone.wait(day - SECOND);
    assert_eq!(phone.left(), 2);
    phone.told();
    phone.wait(HOUR);
    assert_eq!((phone.told(), phone.left()), ((twice(&event), 0), 0));
    assert_eq!((phone.has_both(&says), phone.has_both(&others)), (false, true));
}

#[test]
fn what_the_server_does_not_have_is_done_with() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    let says = phone.uploads(&image, true);
    let event = phone.sends_event(&says);
    phone.modules.lose_answer_after(0);
    phone.hears_of_event(&image, says, &event);
    // The server has heard of one, and says of the other that it is gone.
    let gone = phone.requests().into_iter().find_map(|request| match request {
        Confirm(claim, _) => Some(claim),
        _ => None,
    });
    assert_eq!(phone.left(), 1);
    now(phone.api.release_media(&gone.unwrap())).unwrap();
    phone.wait(SECOND);
    assert_eq!(phone.left(), 0);
}

#[test]
fn a_message_that_never_went_out_takes_its_files_along() {
    let mut phone = Phone::new();
    let deletes = |phone: &mut Phone, message: &MessageId| {
        let mut mutations = now(phone.media.let_go(&phone.chat, message)).unwrap();
        mutations.push(Mutation::DeleteMessage {
            conversation: phone.chat.clone(),
            id: message.clone(),
        });
        phone.commit_all(mutations);
        phone.settle();
    };
    let image = phone.sends_image();
    let says = phone.uploads(&image, true);
    phone.modules.set_reachable(false);
    deletes(&mut phone, &image);
    // For as long as the server keeps them it is told again.
    phone.wait(24 * HOUR - 3 * SECOND);
    assert_eq!((phone.told(), phone.left()), ((vec![], 4), 2));
    phone.modules.set_reachable(true);
    phone.wait(2 * SECOND);
    assert_eq!((phone.told(), phone.left()), ((vec![], 2), 0));
    assert_eq!((phone.has_both(&says), phone.used()), (false, 0));

    // Of these the server knows nothing, or not that the phone does.
    for requests in [0, 1] {
        let file = phone.sends_file(1);
        phone.modules.lose_answer_after(requests);
        phone.try_upload(&file, true).unwrap_err();
        deletes(&mut phone, &file);
        assert_eq!((phone.told(), phone.left()), (NOTHING, 0));
    }
}

/// It has a wheel on the screen until then, which has to stop.
#[test]
fn a_message_that_is_taken_back_stops_its_upload() {
    let mut phone = Phone::new();
    let image = phone.sends_image();
    phone.server.stop_files_after(Some(1));
    let mut upload = phone.begin_upload(&image, true);
    assert_eq!(phone.state(&image), Some(State::Leaving));
    let (media, chat, id) = (phone.media.clone(), phone.chat.clone(), image.clone());
    let mut let_go = phone.begin(async move { media.let_go(&chat, &id).await });
    let error = upload.now().unwrap().unwrap_err();
    assert_eq!((error.kind, error.is_retryable()), (ErrorKind::Cancelled, false));
    assert_eq!(phone.state(&image), None);
    phone.commit_all(let_go.now().unwrap().unwrap());
    phone.commit(Mutation::DeleteMessage {
        conversation: phone.chat.clone(),
        id: image,
    });
    phone.settle();
    assert_eq!((phone.told(), phone.left(), phone.used()), ((vec![], 2), 0, 0));

    // One that nobody drives any more is not waited for.
    let file = phone.sends_file(1);
    drop(phone.begin_upload(&file, true));
    phone.settle();
    let let_go = now(phone.media.let_go(&phone.chat, &file)).unwrap();
    assert_eq!(let_go.len(), 2);
}

/// Whoever takes the message back does that after its upload has ended, also
/// when that has not even begun.
#[test]
fn an_upload_ends_before_its_files_go() {
    let mut phone = Phone::new();
    phone.server.stop_files_after(Some(1));
    for is_begun in [false, true] {
        let file = phone.sends_file(SIZES[0]);
        let (media, chat, used_for) = (phone.media.clone(), phone.chat.clone(), phone.used_for.clone());
        let mut upload = Box::pin(media.upload(&chat, &file, &used_for, true));
        if is_begun {
            assert_eq!((&mut upload).now_or_never(), None);
        }
        let mut let_go = phone.begin({
            let (media, chat, id) = (media.clone(), chat.clone(), file.clone());
            async move { media.let_go(&chat, &id).await }
        });
        assert_eq!(let_go.now(), None, "somebody is still at it");
        let error = (&mut upload).now_or_never().unwrap().unwrap_err();
        assert_eq!(error.kind, ErrorKind::Cancelled);
        phone.settle();
        let released = let_go.now().unwrap().unwrap();
        assert_eq!(released.len(), 1 + usize::from(is_begun));
        phone.commit_all(released);
        phone.settle();
        assert_eq!((phone.told(), phone.used()), ((vec![], usize::from(is_begun)), 0));
    }
}

/// In a direct chat several events can show the same file, for one because
/// the other person has a new phone.
#[test]
fn a_file_goes_anew_for_each_event_of_a_direct_chat() {
    let mut phone = Phone::new();
    let channel = phone.turns_to_a_direct_chat();
    let image = phone.sends_image();
    let mut all_of_them = Vec::new();
    for _ in 0..2 {
        let says = phone.uploads(&image, true);
        let event = phone.sends_event(&says);
        let shown = now(phone.media.shown(&phone.chat, &image, &phone.room, &event)).unwrap();
        // The state of the message comes into the same commit.
        assert_eq!(phone.left(), 2);
        phone.commit_all(shown);
        phone.settle();
        assert_eq!((phone.told(), phone.left()), ((twice(&event), 0), 0));
        // Nothing is noted for a second word about the same.
        assert_eq!(
            now(phone.media.shown(&phone.chat, &image, &phone.room, &event)).unwrap(),
            []
        );
        all_of_them.push(says);
    }
    phone.wait(48 * HOUR);
    let [first, second] = &all_of_them[..] else {
        unreachable!("two rounds");
    };
    assert!(phone.has_both(first) && phone.has_both(second));
    assert_ne!(first["file"]["url"], second["file"]["url"]);
    assert_ne!(first["file"]["key"], second["file"]["key"]);
    assert_eq!(now(phone.archive.message(&channel, &image)).unwrap(), None);
}

/// The other phone has got it over a channel between the two.
#[test]
fn a_file_that_got_there_in_another_way_goes_from_the_server() {
    let mut phone = Phone::new();
    phone.turns_to_a_direct_chat();
    let image = phone.sends_image();
    let media: Arc<dyn Uploads> = Arc::new(phone.media.clone());
    let (chat, id) = (phone.chat.clone(), image.clone());
    let upload = |phone: &mut Phone| {
        let (media, chat, id) = (media.clone(), chat.clone(), id.clone());
        let upload = phone.begin(async move { media.upload(&chat, &id).await });
        { upload }.now().expect("an end").unwrap()
    };
    let begins = |phone: &Phone| {
        let requests = phone.requests().into_iter();
        let declared = requests.filter_map(|request| match request {
            Declare(declaration) => Some((declaration.used_for, declaration.media_type)),
            _ => None,
        });
        declared.collect::<Vec<_>>()
    };
    let first = upload(&mut phone);
    assert_eq!(begins(&phone), vec![(MediaUse::DirectChat, None); 2]);
    assert_eq!(now(media.uploaded(&chat, &id)).unwrap().as_ref(), Some(&first));
    phone.commit(Mutation::PutMessage(phone.record(&image, first.clone())));

    let let_go = now(media.let_go(&chat, &id)).unwrap();
    phone.commit_all(let_go);
    phone.settle();
    assert_eq!((phone.told(), phone.left(), phone.used()), ((vec![], 2), 0, 0));
    assert!(!phone.has_both(&first));
    assert_eq!(now(media.uploaded(&chat, &id)).unwrap(), None);
    assert_eq!(now(media.let_go(&chat, &id)).unwrap(), [], "that is said once");

    // The message has to go to the server after all.
    let second = upload(&mut phone);
    assert_eq!(begins(&phone).len(), 2);
    assert_ne!(first["file"]["url"], second["file"]["url"]);
    assert_ne!(first["file"]["key"], second["file"]["key"]);
    assert!(phone.has_both(&second));
    let event = phone.sends_event(&second);
    let shown = now(media.shown(&chat, &id, &phone.room, &event)).unwrap();
    phone.commit_all(shown);
    phone.settle();
    assert_eq!((phone.told(), phone.left()), ((twice(&event), 0), 0));
}

/// Before the phone goes to sleep, or the account to another one.
#[test]
fn everything_can_be_told_at_once() {
    let mut phone = Phone::new();
    assert_eq!(now(phone.media.settle_all()), Ok(()));
    phone.stop.abort();
    let image = phone.sends_image();
    let says = phone.uploads(&image, true);
    let event = phone.sends_event(&says);
    phone.hears_of_event(&image, says, &event);
    let unsent = phone.sends_file(1);
    phone.uploads(&unsent, true);
    assert_eq!(phone.told(), NOTHING);

    phone.modules.lose_answer_after(0);
    let error = now(phone.media.settle_all()).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    // One of them is through, and that of the message that is not out yet
    // waits.
    assert_eq!((phone.told(), phone.left()), ((twice(&event), 0), 2));
    assert_eq!(now(phone.media.settle_all()), Ok(()));
    assert_eq!((phone.told(), phone.left()), ((vec![event], 0), 1));
}
