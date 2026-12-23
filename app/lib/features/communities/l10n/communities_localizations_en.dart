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
      'The name and the description are not encrypted. Everybody who has the community\'s link can see the name.';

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
      'The server\'s default applies for now; you can change it later.';

  @override
  String get communitiesCreated => 'Community created';

  @override
  String get communitiesCreateUnsure =>
      'It may have been created all the same. Look on the Communities page before you try again.';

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
      'Your answer is not encrypted: those who review it can read it, and so can the servers that pass it on.';

  @override
  String get communitiesJoinSeen =>
      'Once you join, the people in it see your name and picture, and can find out your account ID.';

  @override
  String get communitiesApplySeen =>
      'Those who review it see your name and your account ID.';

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
  String get communitiesIsBanned =>
      'This community banned you, so you cannot join now.';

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
      'The name, the description, the server and how people join are what the other side wrote. Until you accept, the app fetches nothing from there.';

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
      'You cannot join until they lift the ban.';

  @override
  String get communitiesProfile => 'About this community';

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
      'The server\'s service account looks wrong';

  @override
  String get communitiesServiceDeviceText =>
      'The service account that set up this community should never have a device of its own, but now there is one: somebody signed in with it, or the server made it up. The app gives it no keys, so it cannot read encrypted messages.';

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
  String get communitiesErrorNotFound =>
      'This community cannot be found. The link may be incomplete, or the community is gone.';

  @override
  String get communitiesErrorDissolved => 'This community was dissolved.';

  @override
  String get communitiesErrorUnreachable =>
      'The community\'s server cannot be reached. Try again later.';

  @override
  String get communitiesErrorServerBlocked =>
      'Your server does not deal with the community\'s server, so you can neither see nor join it.';

  @override
  String get communitiesErrorBlocked =>
      'Your server blocked this community, so you can neither see nor join it.';

  @override
  String get communitiesErrorForbidden =>
      'You cannot do this now. The way people join may have changed, or the community banned you.';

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
