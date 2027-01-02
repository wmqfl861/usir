// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'communities_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class CommunitiesLocalizationsEn extends CommunitiesLocalizations {
  CommunitiesLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get communitiesTab => 'Communities';

  @override
  String get communitiesTitle => 'Communities';

  @override
  String get communitiesEmpty => 'No communities yet';

  @override
  String get communitiesEmptyHint =>
      'Look for public communities above, open the link of a community that somebody sent you, or scan its QR code.';

  @override
  String get communitiesReadOnly =>
      'This phone can only read now, not join communities or send.';

  @override
  String get communitiesInvitations => 'Invitations';

  @override
  String get communitiesJoined => 'Your communities';

  @override
  String get communitiesPending => 'Not joined yet';

  @override
  String get communitiesEnded => 'No longer a member';

  @override
  String get communitiesPast => 'Past communities';

  @override
  String communitiesPastCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count communities',
      one: '1 community',
    );
    return '$_temp0';
  }

  @override
  String get communitiesNoPast => 'No past communities';

  @override
  String get communitiesNameless => 'Community without a name';

  @override
  String communitiesUnread(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count unread',
      one: '1 unread',
    );
    return '$_temp0';
  }

  @override
  String get communitiesCreate => 'Create a community';

  @override
  String get communitiesNewName => 'Name your community';

  @override
  String get communitiesNewNameText =>
      'The name and the description are not encrypted. Everybody who has the community’s link can see the name.';

  @override
  String get communitiesName => 'Name';

  @override
  String get communitiesDescriptionField => 'Description (optional)';

  @override
  String communitiesTooLong(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '$maxString characters at most';
  }

  @override
  String get communitiesNewJoinMode => 'How do people join?';

  @override
  String get communitiesNewOpenText =>
      'Anyone can join; not encrypted: everybody in it can read it, and so can the servers.';

  @override
  String get communitiesNewApprovalText =>
      'End-to-end encrypted. People apply, and you or an admin decide.';

  @override
  String get communitiesNewInviteText =>
      'End-to-end encrypted. Only people whom you or an admin invite can join, and nobody finds it by searching.';

  @override
  String get communitiesNewJoinModeNote =>
      'The first two can be listed in the public directory later, so that people find them.\nEncryption cannot be turned off again: after either of the last two, it can never become a community that anyone can join.';

  @override
  String get communitiesNewRetention => 'How long are chat messages kept?';

  @override
  String get communitiesNewRetentionDefault =>
      'The server’s default applies for now; you can change it later.';

  @override
  String get communitiesCreated => 'Community created';

  @override
  String get communitiesCreateUnsure =>
      'It may have been created all the same. If you change nothing and try again, there will not be a second one.';

  @override
  String get communitiesMuted => 'Muted';

  @override
  String get communitiesOwnerLine => 'Owner';

  @override
  String get communitiesAdminLine => 'Admin';

  @override
  String get communitiesMemberLine => 'Member';

  @override
  String get communitiesOpenMark => 'Anyone can join; not encrypted';

  @override
  String get communitiesEncrypted => 'End-to-end encrypted';

  @override
  String communitiesToReview(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count applications',
      one: '1 application',
    );
    return '$_temp0 to review';
  }

  @override
  String get communitiesHandover =>
      'Waiting for an admin to hand over the channels';

  @override
  String get communitiesServerDown => 'Its server cannot be reached';

  @override
  String get communitiesInvited => 'You are invited';

  @override
  String get communitiesApplied => 'Applied, waiting for an admin';

  @override
  String get communitiesRejected => 'Application turned down';

  @override
  String get communitiesUndone => 'Joining was undone';

  @override
  String get communitiesLeft => 'You left';

  @override
  String get communitiesNotJoined => 'You did not join';

  @override
  String get communitiesRemoved => 'You were removed';

  @override
  String get communitiesBlocked => 'Blocked by a server';

  @override
  String get communitiesBanned => 'You were banned';

  @override
  String get communitiesDissolved => 'This community was dissolved';

  @override
  String get communitiesJoinMode => 'How people join';

  @override
  String get communitiesModeOpen => 'Anyone can join';

  @override
  String get communitiesModeOpenText =>
      'Everybody who joins can read what is in it, and so can the servers. It is encrypted only on its way.';

  @override
  String get communitiesModeApproval => 'By application';

  @override
  String get communitiesModeApprovalText =>
      'The owner or an admin decides who gets in. The servers cannot read what is in it.';

  @override
  String get communitiesModeInvite => 'By invitation';

  @override
  String get communitiesModeInviteText =>
      'Only people whom the owner or an admin invites can join. The servers cannot read what is in it.';

  @override
  String get communitiesCommunity => 'Community';

  @override
  String get communitiesServer => 'Server';

  @override
  String get communitiesId => 'Community ID';

  @override
  String get communitiesMembers => 'Members';

  @override
  String communitiesMemberCount(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$countString people',
      one: '1 person',
    );
    return '$_temp0';
  }

  @override
  String get communitiesDescription => 'Description';

  @override
  String get communitiesWhen => 'When';

  @override
  String communitiesReason(String reason) {
    return 'Reason: $reason';
  }

  @override
  String get communitiesByOperator => 'Done by the operator of the server';

  @override
  String get communitiesBlockedHere => 'Your server blocked this community.';

  @override
  String communitiesBlockedServerHere(String server) {
    return 'This community is on $server, and your server no longer deals with that server.';
  }

  @override
  String communitiesBlockedServerThere(String server) {
    return 'This community is on $server, and that server no longer deals with yours.';
  }

  @override
  String communitiesBlockedText(String again) {
    return 'Nobody in the community removed you. You can join again once the block is lifted. Tap “$again” to try.';
  }

  @override
  String communitiesBlockedBefore(String server) {
    return 'You are not a member any more because $server stopped dealing with your server. Whether that is still so shows only when you join.';
  }

  @override
  String get communitiesBannedBefore =>
      'This community banned you. Whether that is still so shows only when you join.';

  @override
  String get communitiesKept =>
      'What you received before is still on this phone.';

  @override
  String get communitiesGone => 'This community is no longer in your list';

  @override
  String get communitiesAsk => 'This community is on another server';

  @override
  String communitiesAskText(String server) {
    return 'To show what it is, the app has to ask $server. That server learns that somebody opened this link and which server that person uses. If the link was made for you alone, it knows that it was you.';
  }

  @override
  String get communitiesGoOn => 'Go on';

  @override
  String get communitiesQuestion => 'Question for applicants';

  @override
  String get communitiesAnswer => 'Your answer';

  @override
  String get communitiesAnswerSeen =>
      'Your answer is not encrypted. Others in the community and the servers that pass it on may see it, too. It is deleted once the application is answered or withdrawn.';

  @override
  String get communitiesJoinSeen =>
      'Once you join, the people in it see your name and picture, and can find out your account ID.';

  @override
  String get communitiesApplySeen =>
      'Those who review it see your name and your account ID, and others in the community can find them out.';

  @override
  String communitiesOwnNameless(String name) {
    return 'People in the community see “$name”. You can choose a name first, or, once you are in, a nickname only for that community.';
  }

  @override
  String get communitiesJoin => 'Join';

  @override
  String get communitiesApply => 'Apply to join';

  @override
  String get communitiesJoinedNow => 'Joined';

  @override
  String get communitiesAppliedNow => 'Application sent';

  @override
  String get communitiesInviteOnly => 'You need an invitation first';

  @override
  String get communitiesInviteOnlyText =>
      'Send your own QR code or link to the owner or an admin of this community and ask them to invite you.';

  @override
  String get communitiesOwnCode => 'Show my QR code';

  @override
  String get communitiesFull => 'It is full';

  @override
  String communitiesFullText(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return 'This community can have $maxString members. Somebody has to leave before you can join.';
  }

  @override
  String communitiesFullApplyText(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return 'This community can have $maxString members. You can apply now, but somebody has to leave before you can get in.';
  }

  @override
  String get communitiesIsMember => 'You are already in this community.';

  @override
  String get communitiesIsInvited =>
      'You already have an invitation to this community.';

  @override
  String get communitiesIsApplied =>
      'You have applied already and are waiting for an answer.';

  @override
  String get communitiesOpen => 'Open the community';

  @override
  String get communitiesOpenInvitation => 'See the invitation';

  @override
  String get communitiesOpenApplication => 'See your application';

  @override
  String get communitiesInvitedText =>
      'Once you accept, the people in it see your name and picture, and can find out your account ID.';

  @override
  String get communitiesUnchecked => 'Nobody checked this';

  @override
  String get communitiesUncheckedText =>
      'The name, the description, the server, how people join and the name of who invited you are what the other side wrote. Until you accept, the app fetches nothing from there.';

  @override
  String get communitiesTheirDescription => 'What they say about it';

  @override
  String get communitiesAccept => 'Accept';

  @override
  String get communitiesDecline => 'Decline';

  @override
  String get communitiesDeclineTitle => 'Decline this invitation?';

  @override
  String get communitiesDeclineText => 'They can invite you again later.';

  @override
  String get communitiesDeclined => 'Declined';

  @override
  String get communitiesInviter => 'Invited by';

  @override
  String get communitiesBlockInviter => 'Block who invited you';

  @override
  String get communitiesBlockInviterText =>
      'They can no longer invite you either. This invitation is declined as well, so if you want to report it, do so first.';

  @override
  String get communitiesAppliedText =>
      'If they turn you down, the news may not reach you. When you have waited long, you can withdraw your application and apply again.';

  @override
  String get communitiesWithdraw => 'Withdraw application';

  @override
  String get communitiesWithdrawTitle => 'Withdraw your application?';

  @override
  String get communitiesWithdrawText => 'You can apply again afterwards.';

  @override
  String get communitiesWithdrawn => 'Withdrawn';

  @override
  String get communitiesRejectedText => 'You can apply again.';

  @override
  String get communitiesNotJoinedText =>
      'You withdrew your application, or the invitation ended.';

  @override
  String get communitiesDissolvedText =>
      'Its channels are closed, and nobody can join any more.';

  @override
  String get communitiesApplyAgain => 'Apply again';

  @override
  String get communitiesJoinAgain => 'Join again';

  @override
  String get communitiesTryAgain => 'Try again';

  @override
  String get communitiesUndoneUnknown =>
      'The server did not say why. You can try again later.';

  @override
  String get communitiesBannedText =>
      'You cannot join until they lift the ban. Only trying again shows whether they have.';

  @override
  String get communitiesProfile => 'About this community';

  @override
  String get communitiesCode => 'QR code of the community';

  @override
  String get communitiesCodeRow => 'QR code and link';

  @override
  String get communitiesCodeRowText =>
      'Pass them on to people who want to join';

  @override
  String get communitiesCodeOpen =>
      'Whoever scans the code or opens the link can join.';

  @override
  String get communitiesCodeApproval =>
      'Whoever scans the code or opens the link can apply. The owner or an admin lets them in.';

  @override
  String get communitiesCodeInvite =>
      'The code and the link only show what the community is. Whoever wants to join gives their own QR code or link to the owner or an admin, who can invite them.';

  @override
  String get communitiesCodeLink =>
      'Whoever has the link can see the name, the picture and the number of members.';

  @override
  String get communitiesRole => 'Your role';

  @override
  String get communitiesRetention => 'Chat messages are kept';

  @override
  String communitiesRetentionDays(int days) {
    String _temp0 = intl.Intl.pluralLogic(
      days,
      locale: localeName,
      other: '$days days',
      one: '1 day',
    );
    return '$_temp0';
  }

  @override
  String get communitiesRetentionText =>
      'After that the server deletes them; other servers may do so earlier. Announcements and group files stay until the owner deletes them.';

  @override
  String get communitiesHistory => 'New members see earlier chat messages';

  @override
  String get communitiesYes => 'Yes';

  @override
  String get communitiesNo => 'No';

  @override
  String get communitiesServiceDevice =>
      'The server’s service account looks wrong';

  @override
  String get communitiesServiceDeviceText =>
      'The service account that set up this community should never have a device of its own, but now there is one: somebody logged in with it, or the server made it up. The app gives it no keys, so it cannot read encrypted messages.';

  @override
  String get communitiesOutsiders => 'Non-members in the channels';

  @override
  String communitiesOutsidersText(String listed) {
    String _temp0 = intl.Intl.selectLogic(listed, {
      'yes': 'ask the operator of the server',
      'other':
          'tell the owner or an admin, who can see which accounts they are',
    });
    return 'The list of members does not have them. The app gives them no keys, so they cannot read encrypted messages. The server may not have taken people out of the channels yet after they left, or it let these accounts in. If this stays, $_temp0.';
  }

  @override
  String communitiesOutsidersMore(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'and $count more',
      one: 'and 1 more',
    );
    return '$_temp0';
  }

  @override
  String get communitiesClosing => 'This community is being closed';

  @override
  String communitiesClosingBanner(String time) {
    return 'The operator of its server is closing this community. It will be dissolved on $time, unless they call it off before then.';
  }

  @override
  String communitiesClosingText(String time) {
    return 'The operator of its server is closing it. It will be dissolved on $time, unless they call it off before then.';
  }

  @override
  String get communitiesClosingInside =>
      'Nobody can write in it or change its settings now. What was written before can still be read.';

  @override
  String get communitiesClosingWhy => 'Why, and how to appeal';

  @override
  String get communitiesClosingOutside =>
      'Nobody can join it or apply to it now.';

  @override
  String get communitiesDeletionTitle => 'Why it was deleted';

  @override
  String get communitiesDeletionBy =>
      'The operator of the server deleted what you sent';

  @override
  String communitiesDeletionGone(String time, String server) {
    return 'The operator of $server deleted what you sent in this community on $time. It cannot be brought back.';
  }

  @override
  String communitiesDeletionKept(String time, String server) {
    return 'The operator of $server deleted from the server what you sent on $time. It cannot be brought back. Phones that already have it keep it.';
  }

  @override
  String get communitiesDeletionAt => 'Deleted on';

  @override
  String communitiesDeletionUnknown(String server) {
    return 'The reason is not known here. You can ask the operator of $server.';
  }

  @override
  String get communitiesDeletionAppeal => 'You can appeal';

  @override
  String get communitiesDeletionAppealOfficial =>
      'If you think this was a mistake, write to us. What is deleted cannot be brought back, but if your appeal succeeds, you can send it again. The address and what to write are on our website.';

  @override
  String communitiesDeletionAppealOwn(String server) {
    return 'If you think this was a mistake, ask the operator of $server. We do not run that server. What is deleted cannot be brought back, but if they agree, you can send it again.';
  }

  @override
  String get communitiesDeletionAppealHow => 'Reasons and how to appeal';

  @override
  String get communitiesServerDownText =>
      'Members on other servers can still talk to each other. Joining, inviting and changing settings have to wait until it is back.';

  @override
  String get communitiesMute => 'Mute';

  @override
  String get communitiesMuteText =>
      'No notifications for new messages here. The number of unread ones still shows.';

  @override
  String get communitiesMentions => 'Notify me when I am mentioned';

  @override
  String get communitiesLeave => 'Leave the community';

  @override
  String communitiesLeaveTitle(String name) {
    return 'Leave “$name”?';
  }

  @override
  String get communitiesLeaveOpenText =>
      'What you received stays on this phone, and nothing new comes. You can join again at any time.';

  @override
  String get communitiesLeaveText =>
      'What you received stays on this phone, and nothing new comes. To come back you have to apply again or be invited.';

  @override
  String get communitiesLeaveNow => 'Leave';

  @override
  String get communitiesLeftNow => 'You left';

  @override
  String get communitiesOwnerStays =>
      'The owner cannot leave without handing the community over or dissolving it.';

  @override
  String get communitiesOwnerStaysClosing =>
      'The owner cannot leave, but can dissolve it right now.';

  @override
  String get communitiesNoChannels => 'The channels are not ready yet';

  @override
  String get communitiesChannelComing => 'This channel is not ready yet';

  @override
  String get communitiesComingText =>
      'The server is still at work on it. This page changes by itself once that is done.';

  @override
  String get communitiesChannelNameless => 'Channel without a name';

  @override
  String communitiesChannelGone(String name) {
    return 'The channel “$name” is gone';
  }

  @override
  String get communitiesNotIn => 'Not in it yet';

  @override
  String get communitiesEntering => 'Getting into this channel';

  @override
  String get communitiesEnteringText =>
      'This usually takes seconds. If nothing happens, check whether the phone is online.';

  @override
  String get communitiesWaitingChat => 'You are not in this channel yet';

  @override
  String communitiesWaitingChatText(String time) {
    return 'An admin has to open U社, whose phone then hands you the messages from before you joined. If nobody has by $time, you get in anyway, without those messages.';
  }

  @override
  String get communitiesWaitingNews => 'No announcements to see yet';

  @override
  String get communitiesWaitingNewsText =>
      'An admin has to open U社, whose phone then hands you the announcements so far. This waits for as long as it takes, and there is nothing you have to do.';

  @override
  String get communitiesWaitingFiles => 'No group files to see yet';

  @override
  String get communitiesWaitingFilesText =>
      'An admin has to open U社, whose phone then hands you the files so far. This waits for as long as it takes, and there is nothing you have to do.';

  @override
  String get communitiesWriteNews => 'Announce to everyone';

  @override
  String get communitiesKeptOpen => 'See what is on this phone';

  @override
  String get communitiesDelete => 'Delete from this phone';

  @override
  String communitiesDeleteTitle(String name) {
    return 'Delete “$name” from this phone?';
  }

  @override
  String get communitiesDeleteText =>
      'The messages are deleted from this phone, and nobody can bring them back. The other members keep theirs.';

  @override
  String get communitiesDeleteRowText =>
      'It goes off your list of communities. This phone has no messages of it.';

  @override
  String get communitiesDeleteNow => 'Delete';

  @override
  String get communitiesDeleted => 'Deleted';

  @override
  String get communitiesKeptPanel =>
      'You are not in this community. Here is only what is still on this phone.';

  @override
  String get communitiesFilesNone => 'No group files yet';

  @override
  String get communitiesFilesNoneText =>
      'Files stay here until whoever uploaded them, the owner or an admin deletes them.';

  @override
  String get communitiesFilesUpload => 'Upload a file';

  @override
  String communitiesFilesUploadLimit(String limit) {
    return 'Up to $limit per file';
  }

  @override
  String get communitiesFilesOlder => 'Fetching older files';

  @override
  String get communitiesFilesOlderFailed =>
      'Older files did not arrive. Tap here to try again.';

  @override
  String get communitiesPhoneNoFiles => 'No group files on this phone';

  @override
  String get communitiesPhoneOlderFiles => 'Older files are not on this phone';

  @override
  String get communitiesFilesHandedOver =>
      'The files below were here before this phone was, so the app cannot check who uploaded them.';

  @override
  String get communitiesFilesHandedOverTo =>
      'From here down, the app can check again who uploaded the files.';

  @override
  String get communitiesFilesOldBackup =>
      'From a backup from before the keys changed: the app cannot check who uploaded it';

  @override
  String get communitiesFilesDeletedByOperator =>
      'The operator of the server has deleted it from there';

  @override
  String get communitiesFilesDeletedOwn =>
      'The operator of the server deleted a file of yours';

  @override
  String get communitiesFilesWhy => 'See why';

  @override
  String get communitiesFilesKeyMissing =>
      'The key of this file is not here yet. The file shows as soon as it is.';

  @override
  String get communitiesFilesNotThereYet =>
      'This file was sent before you joined or just after, or before you logged in on this phone, so it cannot be opened here. If it stays like this, you can ask for it to be sent again.';

  @override
  String get communitiesFilesDamaged =>
      'There is a file here whose details are damaged and cannot be read';

  @override
  String get communitiesFilesNotEncrypted =>
      'One file is not encrypted, and nobody can tell who uploaded it, so the app does not open it';

  @override
  String get communitiesFilesUnknownDevice =>
      'One file came from a device that nobody vouches for, and nobody can tell who uploaded it, so the app does not open it';

  @override
  String communitiesFilesAsItIs(String name) {
    return 'Upload “$name” as it is?';
  }

  @override
  String get communitiesFilesAsItIsText =>
      'Photos and videos often say where and when they were taken. The app cannot take that out of this one. Once it is up, everyone in the community can get it.';

  @override
  String get communitiesFilesAsItIsConfirm => 'Upload as it is';

  @override
  String communitiesFilesUploaded(String name, String time) {
    return 'Uploaded by $name on $time';
  }

  @override
  String get communitiesFilesStopUpload => 'Stop uploading';

  @override
  String get communitiesFilesForget => 'Do not upload it';

  @override
  String get communitiesFilesLook => 'View the image';

  @override
  String communitiesFilesDeleteTitle(String name) {
    return 'Delete “$name”?';
  }

  @override
  String get communitiesFilesDeleteText =>
      'The official app takes it off everybody’s group files, and the servers delete it. Whoever saved a copy still has it.';

  @override
  String get communitiesFilesDeleted => 'Deleted';

  @override
  String communitiesFilesNotDeleted(String reason) {
    return 'Not deleted: everybody can still see it. $reason';
  }

  @override
  String get communitiesFilesDeleteAgain => 'Try to delete it again';

  @override
  String get communitiesFilesGoneMeanwhile => 'The file has been deleted';

  @override
  String communitiesFilesSpace(String used, String limit) {
    return '$used of $limit used';
  }

  @override
  String get communitiesFilesSpaceTitle => 'Space for files';

  @override
  String communitiesFilesSpaceText(String server, String limit) {
    return 'Files that members with an account on $server upload in this community can take $limit altogether. Files in announcements count too, and so do images, voice messages and files in the chat channels until they expire. Members with an account on another server use the space there.';
  }

  @override
  String get communitiesFilesFull =>
      'The space for files is used up, so nothing can be uploaded now. That changes once the owner or an admin has deleted some group files.';

  @override
  String get communitiesFilesFullAdmin =>
      'The space for files is used up, so nobody can upload now. That changes once you have deleted some group files.';

  @override
  String get communitiesFilesUsage => 'See how much each member uses';

  @override
  String get communitiesFilesAdminsOnly =>
      'Only the owner and the admins can upload group files';

  @override
  String get communitiesFilesMutedAll =>
      'Everyone is muted: only the owner and the admins can upload';

  @override
  String get communitiesFilesClosing =>
      'This community is being closed. Nobody can upload to it any more.';

  @override
  String communitiesFilesMuted(String time) {
    return 'You are muted. You can upload again after $time.';
  }

  @override
  String get communitiesPinned => 'Pinned announcements';

  @override
  String communitiesPinnedCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count pinned announcements',
      one: '1 pinned announcement',
    );
    return '$_temp0';
  }

  @override
  String get communitiesPinnedNone => 'No pinned announcements';

  @override
  String get communitiesPin => 'Pin';

  @override
  String get communitiesUnpin => 'Unpin';

  @override
  String get communitiesPinnedShow => 'Show in the channel';

  @override
  String communitiesErrorTooManyPinned(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return 'At most $maxString announcements can be pinned. Unpin one first, then pin this one.';
  }

  @override
  String get communitiesFindMember => 'Find by nickname';

  @override
  String get communitiesFindMemberOrId => 'Find by nickname or account ID';

  @override
  String get communitiesFindClear => 'Clear';

  @override
  String communitiesTeamCount(int count) {
    return 'Owner and admins ($count)';
  }

  @override
  String communitiesOthersCount(int count) {
    return 'Members ($count)';
  }

  @override
  String communitiesInvitedCount(int count) {
    return 'Invited, not joined yet ($count)';
  }

  @override
  String get communitiesInvitedKeys =>
      'Since they were invited, new messages in the channels are encrypted for them as well, and they can read those once they join.';

  @override
  String get communitiesNobodyFound => 'Nobody found';

  @override
  String get communitiesMention => 'Mention';

  @override
  String get communitiesMentionEveryone => 'Everyone';

  @override
  String get communitiesMentionNobody => 'There are no other members yet';

  @override
  String get communitiesMe => 'You';

  @override
  String communitiesMutedUntil(String time) {
    return 'Cannot write until $time';
  }

  @override
  String get communitiesMember => 'About this member';

  @override
  String get communitiesMemberGone => 'No longer in this community';

  @override
  String get communitiesMemberInvited => 'Has not accepted the invitation yet';

  @override
  String get communitiesMemberInvitedText =>
      'You can start a private chat from here once they have joined.';

  @override
  String get communitiesAccountId => 'Account ID';

  @override
  String get communitiesAccountIdText =>
      'Only the owner and the admins see it in the app.';

  @override
  String get communitiesStartChat => 'Start a private chat';

  @override
  String get communitiesNickname => 'Your nickname here';

  @override
  String get communitiesNicknameNone => 'None';

  @override
  String get communitiesNicknameHeading => 'What are you called here?';

  @override
  String communitiesNicknameText(String name) {
    return 'Only for “$name”. Without one, people see the name of your account.';
  }

  @override
  String get communitiesNicknameField => 'Nickname';

  @override
  String get communitiesNicknameNote => 'It is still the same account';

  @override
  String get communitiesNicknameNoteText =>
      'The owner and the admins see your account ID, and other members can find it out by technical means, and with it the name and the picture of your account. To keep things apart for good you need another account.';

  @override
  String get communitiesSave => 'Save';

  @override
  String get communitiesNicknameSaved =>
      'Saved. The channels follow within seconds';

  @override
  String get communitiesPictureSet => 'Add a picture';

  @override
  String get communitiesPictureChange => 'Change the picture';

  @override
  String get communitiesPictureNew => 'Choose another one';

  @override
  String get communitiesPictureRemove => 'Remove it';

  @override
  String get communitiesPictureUnsupported =>
      'This picture cannot be used. Try another one.';

  @override
  String get communitiesOwnPicture => 'Your picture here';

  @override
  String get communitiesOwnPictureThere => 'There is one';

  @override
  String communitiesOwnPictureText(String name) {
    return 'Only for “$name”. Everywhere else people see the picture of your account. It is not encrypted, so servers can see it too.';
  }

  @override
  String communitiesOwnPictureNoneText(String name) {
    return 'People see the picture of your account here. You can choose another one only for “$name”. It is not encrypted, so servers can see it too.';
  }

  @override
  String get communitiesOwnPictureNote => 'It is still the same account';

  @override
  String get communitiesOwnPictureChanged =>
      'Saved. The channels follow within seconds';

  @override
  String get communitiesOwnPictureRemoved =>
      'Removed. The channels follow within seconds';

  @override
  String get communitiesErrorNotFound =>
      'This community cannot be found. The link may be incomplete, or the community is gone.';

  @override
  String get communitiesErrorDissolved => 'This community was dissolved.';

  @override
  String get communitiesErrorUnreachable =>
      'The community’s server cannot be reached. Try again later.';

  @override
  String get communitiesErrorServerBlocked =>
      'Your server does not deal with the community’s server, so you can neither see nor join it.';

  @override
  String get communitiesErrorBlocked =>
      'Your server blocked this community, so you can neither see nor join it.';

  @override
  String get communitiesErrorForbidden =>
      'You cannot do this now. The way people join may have changed, or the community banned you.';

  @override
  String get communitiesErrorStillBanned =>
      'You still cannot join. Most likely they have not lifted the ban. The way people join may also have changed.';

  @override
  String get communitiesErrorNotAllowed =>
      'You cannot do this now. You may no longer be in this community, or what you may do there has changed.';

  @override
  String get communitiesErrorMayBeSent =>
      'The server did not answer last time, so the message may already be in the channel. If you send it again, others may see it twice.';

  @override
  String get communitiesLimitMembers =>
      'The community is full. Somebody has to leave before you can join.';

  @override
  String communitiesLimitMembersMax(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return 'The community is full: it can have $maxString members. Somebody has to leave before you can join.';
  }

  @override
  String get communitiesLimitJoined =>
      'Your account is in as many communities as its server allows. Leave one first.';

  @override
  String communitiesLimitJoinedMax(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return 'Your account can be in $maxString communities at the same time, and it is. Leave one first.';
  }

  @override
  String get communitiesLimitOwned =>
      'Your account owns as many communities as its server allows.';

  @override
  String communitiesLimitOwnedMax(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return 'Your account can own $maxString communities, and it does.';
  }

  @override
  String get communitiesLimitUnknown =>
      'A limit of the server is reached, so this does not work now.';
}
