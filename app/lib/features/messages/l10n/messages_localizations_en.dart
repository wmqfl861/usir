// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'messages_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class MessagesLocalizationsEn extends MessagesLocalizations {
  MessagesLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get messagesTab => 'Messages';

  @override
  String get messagesTitle => 'Messages';

  @override
  String get messagesEmpty => 'No private chats yet';

  @override
  String get messagesEmptyHint =>
      'Start one with somebody’s link or account ID, or from the member list of a community.';

  @override
  String get messagesStart => 'New private chat';

  @override
  String get messagesReadOnly => 'This phone can only read now, not send.';

  @override
  String get messagesNameless => 'Account without a name';

  @override
  String get messagesUnchosen => 'Not chosen yet';

  @override
  String get messagesMuted => 'Muted';

  @override
  String messagesUnread(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count unread',
      one: '1 unread',
    );
    return '$_temp0';
  }

  @override
  String messagesOwn(String text) {
    return 'You: $text';
  }

  @override
  String get messagesRequested => 'Request sent, waiting for an answer';

  @override
  String get messagesDeclined => 'Request not accepted';

  @override
  String get messagesPeerLeft => 'They left';

  @override
  String get messagesEnded => 'Ended';

  @override
  String get messagesServerBlocked => 'Your server no longer deals with theirs';

  @override
  String get messagesBlocked => 'Blocked';

  @override
  String get messagesExtraAccount => 'Another account was added';

  @override
  String messagesExtraAccountNamed(String account) {
    return 'The server added another account to this chat: $account. It cannot read your messages.';
  }

  @override
  String get messagesExtraAccountText =>
      'Only a server can add another account. It cannot read your messages, and nothing it sends is shown. You can go on chatting.';

  @override
  String get messagesIdentityChanged =>
      'Their identity does not match; confirm it before you send';

  @override
  String get messagesIdentityChangedText =>
      'The identity that the servers show is not the one that this phone remembers. They may have a new phone or have reset their encryption, or somebody may be posing as them. It is best to ask them in person or by phone first, not in this chat. Until you confirm, nothing is sent to them.';

  @override
  String get messagesIdentityUpdating =>
      'They are changing their key; messages go a little later';

  @override
  String get messagesIdentityUpdatingText =>
      'They are changing their identity key, which usually takes seconds. What you send meanwhile waits on your phone and goes by itself once they are done. There is nothing for you to do.';

  @override
  String get messagesIdentityRefused =>
      'Their identity failed its check; nothing is sent';

  @override
  String get messagesIdentityRefusedText =>
      'Somebody may be posing as them, for example with a key they have replaced. Or this app is too old to read the proof of who they are. Until that is settled, nothing is sent to them.';

  @override
  String get messagesPeerChoice =>
      'Choose who the other person is before you send';

  @override
  String get messagesPeerChoiceText =>
      'This chat was restored from the server and has more than one other account. The phone cannot tell which one is the person you know. Until you choose, nothing is sent.';

  @override
  String get messagesPeerUnconfirmed =>
      'Not confirmed on this phone yet; nothing is sent';

  @override
  String get messagesPeerUnconfirmedText =>
      'This chat was restored from the server, and the phone has only the server’s word for who the other person is. It is best to meet them and scan the QR code on their phone; you can also confirm it yourself. Until then, nothing is sent.';

  @override
  String get messagesNotices => 'Notices';

  @override
  String messagesNoticeCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count notices',
      one: '1 notice',
    );
    return '$_temp0';
  }

  @override
  String get messagesNoNotices => 'No notices';

  @override
  String get messagesNoNoticesHint =>
      'Requests for private chats, applications to join, reports, what came of yours, and changed identities show up here.';

  @override
  String get messagesNoticeRequest => 'Chat request';

  @override
  String get messagesNoticeApplication => 'Application to join';

  @override
  String get messagesNoticeReport => 'New report';

  @override
  String get messagesNoticeReportUnanswered => 'No answer to your report';

  @override
  String get messagesNoticeIdentity => 'Identity does not match';

  @override
  String get messagesNoticeReportDecided =>
      'The operator dealt with your report';

  @override
  String messagesNoticeAbout(String what, String whom) {
    return '$what: $whom';
  }

  @override
  String get messagesRequestTitle => 'Chat request';

  @override
  String messagesRequestSource(String name) {
    return 'From the member list of “$name”';
  }

  @override
  String get messagesRequestSourceUnknown =>
      'From the member list of a community';

  @override
  String get messagesNote => 'Note';

  @override
  String get messagesNoNote => 'They wrote no note.';

  @override
  String get messagesIpTitle =>
      'After you accept, they may see your IP address';

  @override
  String get messagesIpText =>
      'When the two phones connect directly, each sees the IP address of the other.';

  @override
  String get messagesIpHiddenTitle => 'They will not see your IP address';

  @override
  String get messagesIpHiddenText =>
      'Your messages go through relays, which keep nothing.';

  @override
  String get messagesHideIpForPeer => 'Hide IP from this person';

  @override
  String get messagesHideIpForPeerText =>
      'You can change this later in the chat’s details.';

  @override
  String get messagesNoRelay =>
      'Your server has no relay, so the IP cannot be hidden.';

  @override
  String get messagesAccept => 'Accept';

  @override
  String get messagesDecline => 'Decline';

  @override
  String get messagesDeclinedToast => 'Declined';

  @override
  String get messagesRequestGone => 'This request is gone';

  @override
  String get messagesRequestGoneText => 'They may have withdrawn it.';

  @override
  String get messagesStartField => 'Their link or account ID';

  @override
  String get messagesStartHelper =>
      'They can copy their link on their Me page. An account ID looks like @name:server.';

  @override
  String get messagesStartPaste => 'Paste';

  @override
  String get messagesStartUnknown =>
      'This is not a link or account ID of a person. Please check it.';

  @override
  String get messagesStartMalformed =>
      'This link is incomplete or not right. Ask them to copy it again.';

  @override
  String get messagesStartSelf => 'This is your own account.';

  @override
  String get messagesComposeTitle => 'Send a chat request';

  @override
  String get messagesComposeText =>
      'You can write to each other once they accept.';

  @override
  String get messagesNoteField => 'Note, optional';

  @override
  String get messagesNoteHelper =>
      'Text only: no files, and links cannot be tapped. The note is encrypted and goes through the servers.';

  @override
  String messagesNoteTooLong(int max, int over) {
    return 'At most $max characters; $over too many.';
  }

  @override
  String get messagesSendRequest => 'Send request';

  @override
  String get messagesOwnNameless => 'You have no name yet';

  @override
  String get messagesOwnNamelessText =>
      'They only see your account ID, and cannot tell who it is. You can choose a name first.';

  @override
  String get messagesOwnNameChoose => 'Choose a name';

  @override
  String get messagesAlreadyChatting =>
      'You already have a chat with them. No new request was sent.';

  @override
  String get messagesNoteServerTitle => 'The note goes through the servers';

  @override
  String get messagesNoteServerText =>
      '“Never through the server” is on, but a note has to arrive before they accept, so it can only go through the servers, encrypted. The servers cannot read it. If you do not want that, remove the note and send only the request.';

  @override
  String get messagesNoteServerConfirm => 'Send with the note';

  @override
  String get messagesErrorBlocked => 'You blocked them. Unblock them first.';

  @override
  String get messagesErrorServerBlocked =>
      'Your server does not deal with their server, so you cannot chat with them.';

  @override
  String get messagesErrorThirdAccount =>
      'There are more accounts in this chat than the two of you, so your server does not let you in. You can ask them to send another request.';

  @override
  String get messagesErrorUnavailable =>
      'There is no such account, or it has not set up encryption yet. Check the account ID, or ask them to open the app once.';

  @override
  String get messagesErrorUnconfirmed =>
      'Confirm first that it is them: their identity does not match, or your chat with them was restored from the server. You can do that in the chat. Nothing was sent.';

  @override
  String messagesErrorIdentityUpdating(String wait) {
    return 'They are changing their identity key, which usually takes seconds. Try again in $wait.';
  }

  @override
  String get messagesErrorIdentityRefused =>
      'Their identity could not be checked: the servers show no proof for it, or somebody is posing as them. It is the same once they have deleted their account. Meet them and scan the QR code on their phone; you can chat after that.';

  @override
  String messagesErrorRequestLimit(String wait) {
    return 'You have sent as many chat requests as your server allows today. Try again in $wait.';
  }

  @override
  String messagesErrorNudgeLimit(String wait) {
    return 'You cannot ask them again for now. Try again in $wait. Your messages go by themselves once they open the app.';
  }

  @override
  String get messagesErrorState =>
      'This chat has just changed. Go back and look again.';

  @override
  String get messagesErrorGone => 'This chat is gone.';

  @override
  String get messagesInfo => 'Chat details';

  @override
  String get messagesGone => 'This chat was deleted';

  @override
  String get messagesRequestedPanel =>
      'Your request was sent. You can write to each other once they accept.';

  @override
  String get messagesDeclinedPanel => 'Your request was not accepted.';

  @override
  String get messagesPeerLeftPanel =>
      'They left this chat and get nothing you send here. The messages stay on this phone.';

  @override
  String get messagesServerBlockedPanel =>
      'Your server no longer deals with their server, so this chat is over. The messages stay on this phone.';

  @override
  String get messagesRequestVoidPanel =>
      'Your server no longer deals with their server, so this request is void.';

  @override
  String get messagesBlockedPanel =>
      'You blocked them: you get none of their messages and cannot send any.';

  @override
  String get messagesRequestAgain => 'Send another request';

  @override
  String get messagesAccountId => 'Account ID';

  @override
  String get messagesMute => 'Mute';

  @override
  String get messagesMuteText =>
      'No notifications for new messages. The number of unread ones still shows.';

  @override
  String get messagesDelivery => 'How messages travel';

  @override
  String get messagesNeverServer => 'Never through the server';

  @override
  String get messagesNeverServerText =>
      'Messages are kept on no server; when they are not online, the app asks you about every message. Logging in, setting up connections and asking them to come online still go through the servers. When a direct connection fails or “Hide IP” is on, messages go through relays, which keep nothing.';

  @override
  String get messagesHideIp => 'Hide IP';

  @override
  String get messagesHideIpText =>
      'Messages go through relays, so they do not see your IP address. Relays pass messages on and keep nothing.';

  @override
  String get messagesHideIpStuck =>
      'Your server has no relay now, so no connection to them can be made. Messages go through the servers, or wait on this phone while “Never through the server” is on.';

  @override
  String get messagesFollowsOn => 'Default: on';

  @override
  String get messagesFollowsOff => 'Default: off';

  @override
  String get messagesOn => 'On';

  @override
  String get messagesOff => 'Off';

  @override
  String get messagesFollow => 'Follow the default';

  @override
  String get messagesFollowText =>
      'Changing the default on the Me page changes this chat too.';

  @override
  String get messagesBlock => 'Block';

  @override
  String messagesBlockTitle(String name) {
    return 'Block $name?';
  }

  @override
  String get messagesBlockText =>
      'Their messages and requests no longer reach you. In communities that you are both in, you do not see their messages, announcements and files either. They are not told, but the operator of your server can see whom you blocked.';

  @override
  String messagesBlockManaged(String name) {
    return 'They are also in “$name”, which you run. Once they are blocked, you cannot see what they say there, so you cannot act on it.';
  }

  @override
  String messagesBlockManagedMany(int count) {
    return 'They are also in $count communities that you run. Once they are blocked, you cannot see what they say there, so you cannot act on it.';
  }

  @override
  String get messagesBlockManagedPerhaps =>
      'If they are also in a community that you run, you cannot see what they say there once they are blocked, so you cannot act on it.';

  @override
  String get messagesBlockRequestText =>
      'If you want to report them, do so first: once they are blocked, this request no longer shows.';

  @override
  String get messagesBlockConfirm => 'Block';

  @override
  String get messagesBlockedToast => 'Blocked';

  @override
  String get messagesUnblock => 'Unblock';

  @override
  String get messagesUnblockedToast => 'Unblocked';

  @override
  String get messagesDelete => 'Delete chat';

  @override
  String get messagesDeleteText =>
      'The messages are deleted from this phone, and nobody can bring them back. They see that you left.';

  @override
  String get messagesDeleteLeftText =>
      'The messages are deleted from this phone, and nobody can bring them back.';

  @override
  String get messagesDeleteKept =>
      'This phone and later backups keep their account ID and identity key, but no messages. That way the phone notices when somebody poses as this account later.';

  @override
  String get messagesDeleteConfirm => 'Delete';

  @override
  String get messagesDeletedToast => 'Deleted';

  @override
  String get messagesWithdraw => 'Withdraw request';

  @override
  String get messagesWithdrawText =>
      'They no longer see this request, and your note is deleted from this phone.';

  @override
  String get messagesWithdrawConfirm => 'Withdraw';

  @override
  String get messagesWithdrawnToast => 'Request withdrawn';

  @override
  String get messagesContact => 'Their identity';

  @override
  String get messagesContactRow =>
      'How this phone knows them, and how to verify them in person';

  @override
  String get messagesContactVerified => 'Verified in person';

  @override
  String get messagesContactVerifiedText =>
      'You scanned the QR code on their phone, and it matched what the servers show.';

  @override
  String get messagesContactWatch =>
      'Your phone tells you if this identity ever changes.';

  @override
  String get messagesContactFine => 'Nothing looks wrong';

  @override
  String get messagesContactFineText =>
      'So far only the servers say who they are. When you meet, scan the QR code on their phone to be sure that the servers tell the truth.';

  @override
  String get messagesContactFineKey =>
      'Their own key proves this identity. The phone cannot know, though, whether the person who has the key is the one you know. When you meet, scan the QR code on their phone to be sure.';

  @override
  String get messagesContactFineOther =>
      'This is not a U社 account. Only its own server says who they are, and the phone cannot check that.';

  @override
  String get messagesContactNotSetUp => 'Their encryption is not set up yet';

  @override
  String get messagesContactNotSetUpText =>
      'Nothing can be sent to them now. Their app sets it up by itself when they log in. There is nothing for you to do.';

  @override
  String get messagesContactReset => 'Their encryption identity changed';

  @override
  String get messagesContactResetText =>
      'They may have set up encryption anew, for example after losing a phone without a backup. Or a server put one of its own in place. Both look the same on your phone.';

  @override
  String get messagesContactResetKey =>
      'They may have set up encryption anew, for example after losing a phone. Their key proves the new identity, so no server did this, but somebody who got hold of the key could have.';

  @override
  String get messagesContactKeyReplaced => 'Their identity key was replaced';

  @override
  String get messagesContactKeyReplacedText =>
      'The key from before vouches for the new one. They may have replaced it themselves, or somebody who got hold of the old key did. Both look the same on your phone.';

  @override
  String get messagesContactOtherAccount => 'They are on another account';

  @override
  String get messagesContactOtherAccountText =>
      'Your phone knows this key identity from another account. They may have moved to another server, or somebody who got hold of their key registered on this one. Both look the same on your phone.';

  @override
  String get messagesContactOtherUnchecked =>
      'The other account cannot be looked up right now. If they have replaced the key there, it does not show here.';

  @override
  String get messagesContactMeetAgain =>
      'You had verified the identity from before in person. It is best to meet again and scan the new QR code on their phone.';

  @override
  String get messagesContactAsk =>
      'Ask them in person or by phone first, not in a chat: whoever has the new identity answers there. Until you confirm, nothing is sent to them.';

  @override
  String get messagesContactUnconfirmed => 'Not confirmed on this phone';

  @override
  String get messagesContactUnconfirmedText =>
      'The chats on this phone were restored from the server, and it does not remember the identity they had before. It has only the servers’ word for who they are.';

  @override
  String get messagesContactUnconfirmedAsk =>
      'It is best to meet them and scan the QR code on their phone; you can also ask them by phone and then confirm. Until you confirm, nothing is sent to them.';

  @override
  String get messagesContactUpdating => 'They are changing their key';

  @override
  String get messagesContactUpdatingText =>
      'This usually takes seconds. This page looks again by itself. There is nothing for you to do.';

  @override
  String get messagesContactUnproven => 'No proof of their identity yet';

  @override
  String get messagesContactUnprovenText =>
      'They use a key identity, which their own key should prove, but the servers have no such proof.';

  @override
  String get messagesContactUnprovenAsk =>
      'Scan the QR code on their phone in person first; only then can you chat with them in private or invite them to a community. Their app adds the proof when it is online, so you can also look again later.';

  @override
  String get messagesContactUnprovenVerified =>
      'As you verified them in person, you can chat as usual.';

  @override
  String get messagesContactUpdateNeeded => 'Their proof cannot be read';

  @override
  String get messagesContactUpdateNeededText =>
      'Their app may be newer than yours, or somebody tampered with the proof. Update U社 first.';

  @override
  String get messagesContactAfterUpdate =>
      'Look again after that. Until then, nothing is sent to them.';

  @override
  String get messagesContactKeyLeaked => 'One of their keys has leaked';

  @override
  String get messagesContactKeyLeakedText =>
      'One of their earlier keys was replaced with two different ones, so somebody else had it too. The identity that your phone knew before may not be theirs either.';

  @override
  String get messagesContactNotRight => 'Their identity failed its check';

  @override
  String get messagesContactNotRightText =>
      'The proof that the servers show is not right: it may be gone, its signature may not fit, or it may be an earlier one. Somebody may be posing as them. It is the same once they have deleted their account.';

  @override
  String get messagesContactScanOnline =>
      'Meet them and scan the QR code on their phone while it is online. Until then, nothing is sent to them.';

  @override
  String get messagesContactScan =>
      'Meet them and scan the QR code on their phone. Until then, nothing is sent to them.';

  @override
  String get messagesContactLink => 'The link and the servers do not agree';

  @override
  String get messagesContactLinkText =>
      'The identity in the link is not the one that the servers show. The link may be old, or the link or a server may be lying. Ask them for a new link, or meet them and scan the QR code on their phone.';

  @override
  String messagesContactDetail(String detail) {
    return 'For support: $detail';
  }

  @override
  String get messagesContactConfirm => 'Confirm that it is them';

  @override
  String get messagesContactConfirmTitle => 'Is this really them?';

  @override
  String get messagesContactConfirmText =>
      'Once you confirm, messages go to the identity as it is now. If you have not asked them in person or by phone, do not confirm yet.';

  @override
  String get messagesContactConfirmed => 'Confirmed';

  @override
  String get messagesContactChangedAgain =>
      'Their identity changed once more while you were looking. Below is how it is now. Please look at it again.';

  @override
  String get messagesContactNotConfirmable =>
      'This identity cannot simply be confirmed. Verify it in person.';

  @override
  String get messagesContactGone =>
      'There is no such account, or this phone has not checked them yet.';

  @override
  String messagesContactUnknown(String reason) {
    return 'Their identity cannot be looked up right now. That says nothing about them. $reason';
  }

  @override
  String get messagesContactCheck => 'Look and confirm';

  @override
  String get messagesContactWhy => 'See why';

  @override
  String get messagesContactScanned =>
      'The QR code and the servers do not agree';

  @override
  String get messagesContactScannedText =>
      'The identity that you scanned in person is not the one that the servers show. Somebody may be posing as them. Or they have just changed phones or keys, or the code that you scanned was an old one.';

  @override
  String get messagesContactScannedAsk =>
      'Ask them to go online and open their code again, and scan it once more. If you cannot meet, ask them by phone and not in a chat. Until you confirm, nothing is sent to them.';

  @override
  String get messagesVerify => 'Verify in person';

  @override
  String get messagesVerifyRow =>
      'When you meet, scan the QR code on their phone to be sure that this account is theirs';

  @override
  String get messagesVerifyTitle => 'Verify in person';

  @override
  String messagesVerifyWho(String name) {
    return 'Verifying $name';
  }

  @override
  String get messagesVerifyHint =>
      'Ask them to open U社 on their own phone, tap “Me” and then “My QR code”, and let you scan it right there. Photos, screenshots and pictures that somebody sent do not count.';

  @override
  String get messagesVerifyNoCamera =>
      'Only the code on their phone counts, scanned with a camera; a picture does not. Log in on a phone with a camera to verify them.';

  @override
  String get messagesVerifyChecking => 'Checking';

  @override
  String messagesVerifyDone(String name) {
    return 'You verified $name in person';
  }

  @override
  String get messagesVerifyDoneNameless =>
      'You verified this account in person';

  @override
  String get messagesVerifyMutual =>
      'Let them scan your QR code too, so that their phone can be sure who you are.';

  @override
  String get messagesVerifyAgain => 'Scan again';

  @override
  String get messagesVerifyAnother => 'This is the code of another account';

  @override
  String messagesVerifyAnotherText(String name) {
    return 'You came from “$name”, but their phone has another account, so nobody was verified. Ask them right now whether “$name” is their account.';
  }

  @override
  String get messagesVerifyAnotherNameless =>
      'The account on their phone is not the one you came from, so nobody was verified. Ask them right now whether that one is theirs.';

  @override
  String get messagesVerifyScanned => 'Account in the code';

  @override
  String get messagesVerifyOpened => 'Account you came from';

  @override
  String get messagesVerifyYes => 'If it is theirs';

  @override
  String get messagesVerifyYesText =>
      'People can have two accounts, or have moved to another server. Ask them to log in to the account you came from and to open its QR code for you.';

  @override
  String get messagesVerifyNo => 'If it is not';

  @override
  String get messagesVerifyNoText =>
      'The account you came from is posing as them. Do not write to it any more; you can block it.';

  @override
  String get messagesVerifyMismatch =>
      'It does not match. Do not trust this account';

  @override
  String get messagesVerifyMismatchText =>
      'The identity in the code is not the one that the servers show. Somebody may be posing as them, or they have just changed phones or keys and the servers still show what was there before.';

  @override
  String get messagesVerifyMismatchAsk =>
      'Ask them to go online, close the code and open it again, and scan it once more. If it still does not match, tell them in person what matters. This phone remembers that it did not match: until you confirm, nothing is sent to this account.';

  @override
  String get messagesVerifyUpdateText =>
      'So nobody was verified this time. Scan again after the update.';

  @override
  String get messagesVerifyFailed => 'Not verified yet';

  @override
  String get messagesVerifyGone =>
      'The chat or the member that you came from is gone, so nobody was verified.';

  @override
  String get messagesVerifyOwn => 'This is your own QR code';

  @override
  String get messagesVerifyOwnText => 'Scan the one on their phone.';

  @override
  String get messagesVerifyOther => 'This is not the QR code of an account';

  @override
  String get messagesVerifyOtherText =>
      'Ask them to tap “Me” and then “My QR code”.';

  @override
  String get messagesVerifyBrokenText =>
      'Ask them to close the QR code and to open it again.';

  @override
  String get messagesChooseVerified =>
      'The account that you verified is not in this chat';

  @override
  String messagesChooseVerifiedText(String account) {
    return '$account\n\nYou may have been chatting here with another account of theirs, or with somebody else. Ask them right now.';
  }

  @override
  String get messagesChoose => 'Choose who it is';

  @override
  String get messagesChooseText =>
      'This chat was restored from the server, and the phone cannot tell which account you were chatting with. Accounts choose their own names, and anybody can take the same one, so look at the account ID. It is best to meet them and scan the QR code on their phone first.';

  @override
  String get messagesChooseTitle => 'Is this account the person you know?';

  @override
  String messagesChooseConfirmText(String account) {
    return '$account\n\nThe chat then goes on with this account alone, and you cannot change it later. If it is the wrong one, your messages go to somebody else.';
  }

  @override
  String get messagesChooseConfirm => 'It is them';

  @override
  String get messagesChosen => 'Done. You can go on chatting';

  @override
  String get messagesChooseGone => 'This account is not in the chat any more.';

  @override
  String get messagesChooseSettled => 'This is settled already';

  @override
  String get messagesPerson => 'Account';

  @override
  String get messagesPersonServer => 'Server';

  @override
  String get messagesPersonAsk => 'They are on another server';

  @override
  String messagesPersonAskText(String server) {
    return 'To check their identity, the app has to ask $server. That server learns that somebody opened this link and which server that person uses. If the link was made for you alone, it knows that it was you.';
  }

  @override
  String get messagesPersonGoOn => 'Go on';

  @override
  String get messagesPersonChat => 'Start a private chat';

  @override
  String get messagesPersonOpen => 'Open the chat';

  @override
  String get messagesPersonAnyway => 'Start a private chat anyway';

  @override
  String get messagesPersonAnywayTitle =>
      'The link does not fit. Start a chat anyway?';

  @override
  String get messagesPersonAnywayText =>
      'Whoever gets your messages may not be the person who gave you the link.';

  @override
  String get messagesForwardFind => 'Find by name or account ID';

  @override
  String get messagesForwardChats => 'Private chats';

  @override
  String messagesForwardAllChats(int count) {
    return 'All $count private chats';
  }

  @override
  String get messagesForwardNotFound =>
      'No such private chat or community was found';

  @override
  String get messagesForwardNowhere => 'There is nowhere to forward to yet';

  @override
  String get messagesForwardNowhereText =>
      'Start a private chat or join a community first.';

  @override
  String get messagesForwardTo => 'Forward to';

  @override
  String messagesForwardChannel(String name) {
    return 'Channel “$name”';
  }

  @override
  String get messagesForwardNote =>
      'Only the content is sent, not who wrote it or where it comes from.';

  @override
  String get messagesForwardDownload =>
      'It is not on this phone yet, so it is downloaded first.';

  @override
  String get messagesForwardVoiceWaits =>
      'Their phone cannot be reached now. The voice message goes once it can.';

  @override
  String get messagesForwardWaiting =>
      'It is forwarded as soon as it has been downloaded. If you leave this page, it is not forwarded.';

  @override
  String get messagesForwarded => 'Forwarded';

  @override
  String get messagesForwardGone => 'This message is gone';

  @override
  String get messagesForwardGoneText =>
      'It was recalled or deleted, so it cannot be forwarded.';

  @override
  String get messagesBlockedTitle => 'Blocked accounts';

  @override
  String get messagesBlockedEmpty => 'Nobody is blocked';

  @override
  String get messagesBlockedAfter =>
      'After you unblock somebody, the messages that you missed in your private chat still come, as far as the server has kept them. Those in communities do not.';

  @override
  String get messagesBlockedNoneText =>
      'Once you block somebody, their messages and requests no longer reach you, and you do not see what they write in communities. You can block somebody in the details of a private chat or on the page of a member.';

  @override
  String get messagesBlockedFromMembers =>
      'From the member list of a community';
}
