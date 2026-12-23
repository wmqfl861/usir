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
      'Start one with somebody\'s link or account ID, or from the member list of a community.';

  @override
  String get messagesStart => 'New private chat';

  @override
  String get messagesReadOnly => 'This phone can only read now, not send.';

  @override
  String get messagesNameless => 'Account without a name';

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
  String get messagesDirect => 'Direct';

  @override
  String get messagesRelayed => 'Relayed';

  @override
  String get messagesViaServer => 'Via server';

  @override
  String get messagesWaiting => 'Waiting';

  @override
  String messagesOwn(String text) {
    return 'You: $text';
  }

  @override
  String get messagesImage => '[Image]';

  @override
  String get messagesVoice => '[Voice message]';

  @override
  String get messagesVideo => '[Video]';

  @override
  String messagesFile(String name) {
    return '[File] $name';
  }

  @override
  String get messagesRecalledOwn => 'You recalled a message';

  @override
  String get messagesRecalledPeer => 'They recalled a message';

  @override
  String get messagesUnknownKind => '[Update the app to see this]';

  @override
  String get messagesRequested => 'Request sent, waiting for an answer';

  @override
  String get messagesDeclined => 'Request not accepted';

  @override
  String get messagesPeerLeft => 'They left';

  @override
  String get messagesBlocked => 'Blocked';

  @override
  String get messagesExtraAccount => 'Another account was added';

  @override
  String get messagesExtraAccountText =>
      'Only a server can add another account. It cannot read your messages, and nothing it sends is shown. You can go on chatting.';

  @override
  String get messagesIdentityChanged =>
      'Their identity changed; confirm it before you send';

  @override
  String get messagesIdentityChangedText =>
      'They may have a new phone or have reset their encryption, or somebody may be posing as them. It is best to ask them in person or by phone first, not in this chat. Until you confirm, nothing is sent to them.';

  @override
  String get messagesIdentityUpdating =>
      'They are updating; sending has to wait';

  @override
  String get messagesIdentityUpdatingText =>
      'They are changing their identity key, which usually takes seconds. Nothing is sent to them meanwhile. It ends by itself, and there is nothing for you to do.';

  @override
  String get messagesIdentityRefused =>
      'Their identity failed its check; nothing is sent';

  @override
  String get messagesIdentityRefusedText =>
      'Somebody may be posing as them, for example with a key they have replaced. Meet them and scan the QR code on their phone. Until then, nothing is sent to them.';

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
      'This chat was restored from the server, and the phone has only the server\'s word for who the other person is. It is best to meet them and scan the QR code on their phone; you can also confirm it yourself. Until then, nothing is sent.';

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
      'Requests for private chats, applications to join, reports, changed identities and announcements of the operator show up here.';

  @override
  String get messagesNoticeRequest => 'Chat request';

  @override
  String get messagesNoticeApplication => 'Application to join';

  @override
  String get messagesNoticeReport => 'New report';

  @override
  String get messagesNoticeIdentity => 'Identity changed';

  @override
  String get messagesNoticeAnnouncement => 'Server announcement';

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
      'You can change this later in the chat\'s details.';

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
  String get messagesStartCommunity =>
      'This link is of a community, not of a person. Open it on the Communities page.';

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
  String get messagesErrorUnavailable =>
      'There is no such account, or it has not set up encryption yet. Check the account ID, or ask them to open the app once.';

  @override
  String get messagesErrorIdentityChanged =>
      'Their identity changed. Confirm first that it is them. Nothing was sent.';

  @override
  String messagesErrorIdentityUpdating(String wait) {
    return 'They are changing their identity key, which usually takes seconds. Try again in $wait.';
  }

  @override
  String get messagesErrorIdentityRefused =>
      'Their identity could not be checked: their server shows no proof for it, or somebody is posing as them. Meet them and scan the QR code on their phone; you can chat after that.';

  @override
  String messagesErrorRequestLimit(String wait) {
    return 'You have sent as many chat requests as your server allows today. Try again in $wait.';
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
  String get messagesBlockedPanel =>
      'You blocked them: you get none of their messages and cannot send any.';

  @override
  String get messagesRequestAgain => 'Send another request';

  @override
  String get messagesAccountId => 'Account ID';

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
      'Their messages and requests no longer reach you, and neither does what they write in communities. They are not told.';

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
  String get messagesBlockedTitle => 'Blocked accounts';

  @override
  String get messagesBlockedEmpty => 'Nobody is blocked';

  @override
  String get messagesBlockedFromMembers =>
      'From the member list of a community';
}
