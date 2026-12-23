// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'community_admin_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class CommunityAdminLocalizationsEn extends CommunityAdminLocalizations {
  CommunityAdminLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get adminManage => 'Manage community';

  @override
  String adminToDo(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$countString things',
      one: '1 thing',
    );
    return '$_temp0 waiting for you';
  }

  @override
  String get adminApplications => 'Applications';

  @override
  String get adminApplicationsNone => 'No applications to review';

  @override
  String get adminApplicationsNoneText =>
      'When somebody applies to join, the Messages page tells you.';

  @override
  String get adminApplicationsOff => 'You cannot review applications now';

  @override
  String get adminApplicationsOffText =>
      'Only communities that people join by application have any, and their owner and admins review them.';

  @override
  String get adminApproveGives =>
      'When you approve, this phone hands them the announcements, the group files and the chat messages that are still kept, so they see what was there before they joined.';

  @override
  String get adminApproveGivesLess =>
      'When you approve, this phone hands them the announcements and the group files so far. They do not see the chat messages from before they joined.';

  @override
  String get adminTakesTime =>
      'The invitations go out channel by channel, which can take minutes. You do not have to wait on this page; they go on.';

  @override
  String get adminAnswer => 'Answer';

  @override
  String get adminNoAnswer => 'No answer';

  @override
  String get adminApprove => 'Approve';

  @override
  String get adminReject => 'Turn down';

  @override
  String get adminApproved => 'Approved. Every invitation is out.';

  @override
  String get adminRejected => 'Turned down.';

  @override
  String get adminApplicationGone =>
      'This application is gone. They took it back, or another admin dealt with it.';

  @override
  String adminRejectHeading(String name) {
    return 'Turn down $name’s application';
  }

  @override
  String get adminRejectText =>
      'They learn that it was turned down. Unless you ban them, they may apply again.';

  @override
  String get adminReason => 'Reason (optional)';

  @override
  String get adminReasonSeen =>
      'They see it. It is not encrypted, so the servers it passes see it, too.';

  @override
  String get adminPreparing => 'Getting the invitations ready';

  @override
  String get adminInLine => 'In line: other invitations go out first';

  @override
  String get adminSendingSpace => 'Inviting them into the community';

  @override
  String get adminSendingChannels => 'Inviting them into the channels';

  @override
  String get adminSendingWait =>
      'The server asked to wait. They go on by themselves.';

  @override
  String adminSendingCount(int done, int total) {
    final intl.NumberFormat doneNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String doneString = doneNumberFormat.format(done);
    final intl.NumberFormat totalNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String totalString = totalNumberFormat.format(total);

    return '$doneString / $totalString';
  }

  @override
  String get adminStop => 'Stop';

  @override
  String get adminStopped =>
      'Stopped. The invitation into the community is out, but not those into every channel.';

  @override
  String get adminPartly =>
      'They are invited into the community, but not into every channel yet';

  @override
  String get adminPartlyGoesOn =>
      'This phone goes on with them later. There is nothing you have to do.';

  @override
  String get adminGoOn => 'Go on';

  @override
  String get adminIdentityChangedText =>
      'They may have a new phone, or have set up encryption anew. Somebody may also be posing as them. Ask them in person or by phone first. Until you confirm, nothing of the community is handed to them.';

  @override
  String get adminIdentityLostText =>
      'You have a private chat with them, but this phone does not remember the identity they had, for example because the chats were restored from the server. Ask them in person or by phone first. Until you confirm, nothing of the community is handed to them.';

  @override
  String get adminIdentityNotSetUpText =>
      'Their app does that once they log in to U社. Try again then.';

  @override
  String get adminIdentityUpdatingText =>
      'That usually takes seconds. Try again in a minute.';

  @override
  String get adminIdentityRefusedText =>
      'The proof that the servers show is not right, and somebody may be posing as them. Meet them and scan the QR code on their phone. Until then, nothing of the community is handed to them.';

  @override
  String get adminConfirmText =>
      'Once you confirm, what is in the community goes to the identity as it is now. If you have not asked them in person or by phone, do not confirm yet.';

  @override
  String get adminErrorBanned =>
      'They are banned from this community. Lift the ban first.';

  @override
  String get adminErrorBudget =>
      'The server takes no more earlier messages from this phone today.';

  @override
  String get adminErrorLeft => 'They are not in this community any more.';

  @override
  String get adminErrorNobody => 'There is no such account.';

  @override
  String get adminInvite => 'Invite somebody';

  @override
  String get adminInviteRowText => 'Scan their QR code or paste their link';

  @override
  String get adminInviteHint =>
      'Ask them to tap “Me” and then “My QR code” and scan it, or to send you their link.';

  @override
  String adminInviteOther(String from) {
    String _temp0 = intl.Intl.selectLogic(from, {
      'code': 'This is not the QR code of an account',
      'other': 'This is not the link of an account',
    });
    return '$_temp0';
  }

  @override
  String get adminInviteOtherText =>
      'To invite somebody, use their own QR code or link, which their app has under “Me”.';

  @override
  String get adminInviteOff => 'You cannot invite anybody now';

  @override
  String get adminInviteOffText => 'Only the owner and the admins can.';

  @override
  String get adminIsMember => 'They are in this community already.';

  @override
  String get adminIsInvited =>
      'They are invited, and have not accepted yet. If something did not go out last time, invite them again: only what is missing is sent.';

  @override
  String get adminInviteGives =>
      'When you invite them, this phone hands them the announcements, the group files and the chat messages that are still kept. Once they accept, they see what was there before they joined.';

  @override
  String get adminInviteGivesLess =>
      'When you invite them, this phone hands them the announcements and the group files so far. They do not see the chat messages from before they joined.';

  @override
  String get adminInviteOpen =>
      'Anybody can join this community. They get an invitation, and are in once they accept it.';

  @override
  String get adminInviteSend => 'Invite to the community';

  @override
  String get adminInviteAgain => 'Invite again';

  @override
  String get adminInviteSent =>
      'The invitation is out. It is up to them to accept.';

  @override
  String get adminInviteNext => 'Invite somebody else';

  @override
  String get adminWaiting => 'Unfinished invitations';

  @override
  String adminWaitingCount(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$countString members',
      one: '1 member',
    );
    return '$_temp0';
  }

  @override
  String get adminWaitingNone => 'Every invitation is out';

  @override
  String get adminWaitingText =>
      'These members are in the community, but have not been invited into some of its channels, so they cannot see what is in them. The phone that let them in did not finish. Once you say so, this phone can send the rest.';

  @override
  String get adminWaitingWho =>
      'The list comes from the server. Sending the rest hands them what was there before. If you do not know somebody, ask around first.';

  @override
  String get adminWaitingChannels => 'Missing channels';

  @override
  String get adminWaitingChanged =>
      'Their encryption identity changed, so this phone stopped and leaves it to you.';

  @override
  String get adminWaitingSend => 'Send the rest';

  @override
  String adminWaitingSure(String name) {
    return 'Send $name the rest?';
  }

  @override
  String get adminWaitingSureText =>
      'They also get what was in these channels before. Make sure that they belong to your community.';

  @override
  String get adminWaitingSent => 'Every invitation is out.';

  @override
  String get adminWaitingGone =>
      'Nothing is missing any more. Another phone sent the rest, or they left.';

  @override
  String adminWaitingMore(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$countString more members are waiting and show',
      one: '1 more member is waiting and shows',
    );
    return '$_temp0 once those above are done.';
  }

  @override
  String get adminFileUsage => 'Space for files';

  @override
  String get adminFileUsageRowText =>
      'How much each member uses, and deleting group files';

  @override
  String adminFileUsageText(String server) {
    return 'Only members with an account on $server count here, those who use the most first. It is not only group files: files in announcements count too, and so do images, voice messages and files in the chat channels until they expire. Tap a member to see the group files that they uploaded.';
  }

  @override
  String get adminFileUsageNone => 'Nobody uses any space yet';

  @override
  String get adminFileUsageOff => 'You cannot see the space for files now';

  @override
  String get adminFileUsageOffText => 'Only the owner and the admins can.';

  @override
  String adminFilesOf(String name) {
    return 'Group files of $name';
  }

  @override
  String get adminFilesOfNone => 'This member has no group files';

  @override
  String get adminFilesOfNoneText =>
      'The space goes to files in announcements, or to images, voice messages and files in the chat channels. Those in the chat channels go by themselves when they expire.';

  @override
  String adminMembersRowText(String role) {
    String _temp0 = intl.Intl.selectLogic(role, {
      'owner': 'Admins, muting, removing and banning',
      'other': 'Muting, removing and banning',
    });
    return '$_temp0';
  }

  @override
  String get adminMemberManage => 'Manage';

  @override
  String get adminMakeAdmin => 'Make an admin';

  @override
  String adminMakeAdminSure(String name) {
    return 'Make $name an admin?';
  }

  @override
  String get adminMakeAdminText =>
      'Admins review applications and invite people. They mute, remove and ban members, post announcements, and delete messages and group files. Only you can change the community’s settings.';

  @override
  String adminMadeAdmin(String name) {
    return '$name is an admin now';
  }

  @override
  String get adminRevoke => 'Take the admin role away';

  @override
  String adminRevokeSure(String name) {
    return 'Take the admin role away from $name?';
  }

  @override
  String get adminRevokeText =>
      'They stay in the community, but can no longer manage it.';

  @override
  String adminRevoked(String name) {
    return '$name is an ordinary member now';
  }

  @override
  String get adminRemove => 'Remove from the community';

  @override
  String get adminRemoveRowText => 'You can ban them at the same time';

  @override
  String adminRemoveHeading(String name) {
    return 'Remove $name';
  }

  @override
  String get adminRemoveText =>
      'They get no more messages or files, and what they have stays on their phone. Unless you ban them, they can join again the way people join this community.';

  @override
  String get adminRemoveNow => 'Remove';

  @override
  String adminRemoved(String name) {
    return '$name is out of the community';
  }

  @override
  String get adminAlsoBan => 'Ban them as well';

  @override
  String get adminAlsoBanText =>
      'Until the ban is lifted, they cannot join, apply or be invited.';

  @override
  String get adminRemoveAndBan => 'Remove and ban';

  @override
  String get adminRejectAndBan => 'Turn down and ban';

  @override
  String adminBanned(String name) {
    return '$name is out of the community and banned';
  }

  @override
  String get adminRejectedAndBanned => 'Turned down and banned.';

  @override
  String get adminTakeBack => 'Take the invitation back';

  @override
  String adminTakeBackSure(String name) {
    return 'Take back the invitation of $name?';
  }

  @override
  String get adminTakeBackText =>
      'They can no longer use it to join. You can invite them again later.';

  @override
  String get adminTakenBack => 'The invitation is taken back';

  @override
  String get adminMute => 'Mute';

  @override
  String get adminMuteRowText => 'Mute everyone, and see who is muted';

  @override
  String adminMuteHowLong(String name) {
    return 'How long do you want to mute $name? Until then they cannot write in any channel or upload group files.';
  }

  @override
  String get adminMuteAgain => 'Change how long';

  @override
  String get adminUnmute => 'Unmute';

  @override
  String get adminUnmuted => 'Unmuted';

  @override
  String get adminMuteAll => 'Mute everyone';

  @override
  String get adminMuteAllText =>
      'Only the owner and the admins can write and upload group files.';

  @override
  String get adminMuteAllOn => 'Everyone is muted';

  @override
  String adminMutedCount(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    return 'Muted members ($countString)';
  }

  @override
  String get adminMutedNone =>
      'No single member is muted. To mute somebody, open them in the list of members.';

  @override
  String get adminBans => 'Banned accounts';

  @override
  String get adminBansRowText => 'Who cannot come back to this community';

  @override
  String get adminBansNone => 'Nobody is banned';

  @override
  String get adminBansText =>
      'Lifting a ban brings nobody back by itself: they have to join again the way people join this community.';

  @override
  String get adminBanReason => 'Reason';

  @override
  String get adminBannedBy => 'Banned by';

  @override
  String get adminUnban => 'Lift the ban';

  @override
  String get adminUnbanned => 'The ban is lifted.';

  @override
  String get adminUnbannedElsewhere =>
      'No longer banned. Another admin may have lifted it.';

  @override
  String get adminUnconfirmed =>
      'The change is on its way, but the community’s server has not confirmed it, so it is not in effect yet. This page updates by itself once it is. You do not have to wait here.';

  @override
  String adminNotChanged(String part) {
    String _temp0 = intl.Intl.selectLogic(part, {
      'settings': 'The settings did not change',
      'admins': 'The change of an admin did not take effect',
      'channels': 'The change of the channels did not take effect',
      'mute': 'The change of a mute did not take effect',
      'muteAll': 'Muting everyone did not change',
      'listing': 'The entry in the directory did not change',
      'joinQuestion': 'The join question did not change',
      'other': 'The community was not dissolved',
    });
    return '$_temp0';
  }

  @override
  String adminNotChangedWhy(String reason) {
    String _temp0 = intl.Intl.selectLogic(reason, {
      'insufficientPower':
          'You no longer had the right to when the server got to it.',
      'invalidMuteTarget':
          'They are the owner or an admin, who cannot be muted.',
      'limitExceeded': 'It is over a limit of the server.',
      'unsupportedChange': 'The server does not allow this change.',
      'invalidFormat': 'The server does not understand the change. The app may need an update.',
      'other': 'The server did not say why.',
    });
    return '$_temp0';
  }

  @override
  String get adminErrorUnsupported => 'The server does not allow this change.';

  @override
  String get adminErrorMuteTarget =>
      'They are the owner or an admin now, who cannot be muted.';

  @override
  String get adminErrorRefused => 'The server did not take this change.';

  @override
  String adminLimitMuted(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return '$maxString members are muted, which is the most there can be. Unmute some first, or mute everyone.';
  }

  @override
  String get adminOff => 'You cannot manage this community now';

  @override
  String get adminOffText =>
      'Only the owner and the admins can. Your role may have just changed.';
}
