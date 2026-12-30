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
      'They see it. It is not encrypted, so others in the community and the servers it passes may see it, too.';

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
  String get adminIdentityChanged => 'Their encryption identity does not match';

  @override
  String get adminIdentityChangedText =>
      'The identity that the servers show is not the one that this phone remembers. They may have a new phone, or have set up encryption anew. Somebody may also be posing as them. Ask them in person or by phone first. Until you confirm, nothing of the community is handed to them.';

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
  String get adminErrorServerBlocked =>
      'Your server does not deal with the server of this account, so they cannot be invited.';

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
      'Their encryption identity does not match, so this phone stopped and leaves it to you.';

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
  String get adminSettings => 'Community settings';

  @override
  String get adminSaved => 'Saved';

  @override
  String get adminProfile => 'Picture, name and description';

  @override
  String get adminProfileText =>
      'None of this is encrypted. Everybody who has the community’s link can see the picture and the name, and once the community is listed, everybody can see all of it in the public directory.';

  @override
  String get adminPictureChanged => 'The picture is changed';

  @override
  String get adminPictureRemoved => 'The picture is removed';

  @override
  String get adminModeOneWay =>
      'Either of the last two starts end-to-end encryption. After that it can never become a community that anyone can join again.';

  @override
  String get adminModeStays =>
      'The community is end-to-end encrypted, so it can never become one that anyone can join.';

  @override
  String adminModeSure(String mode) {
    return 'Change how people join to “$mode”?';
  }

  @override
  String get adminModeEncrypts =>
      'Every channel starts to be end-to-end encrypted, and that cannot be turned off again. Earlier messages stay unencrypted, and the servers can still read them.';

  @override
  String get adminModeUnlists =>
      'The community also leaves the public directory, and people no longer find it there.';

  @override
  String adminModeApplications(int count) {
    final intl.NumberFormat countNumberFormat =
        intl.NumberFormat.decimalPattern(localeName);
    final String countString = countNumberFormat.format(count);

    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$countString applications are still waiting',
      one: '1 application is still waiting',
    );
    return '$_temp0, and after this you can no longer review them. To let somebody in, do that first.';
  }

  @override
  String get adminModeChange => 'Change';

  @override
  String get adminQuestion => 'Question for applicants';

  @override
  String get adminQuestionNone => 'None';

  @override
  String get adminQuestionText =>
      'People see this question when they apply, and their answer comes with the application. Neither the question nor the answer is encrypted, so others in the community may see them, too. The answer is deleted once the application is answered or withdrawn.';

  @override
  String get adminQuestionField => 'Question (leave it empty to ask nothing)';

  @override
  String get adminRetention => 'How long messages are kept';

  @override
  String get adminRetentionText =>
      'Chat messages that are older are deleted from the server, with the images, voice messages and files in them. What the members have on their phones stays. Announcements and group files stay until the owner deletes them.';

  @override
  String adminRetentionSure(int days) {
    final intl.NumberFormat daysNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String daysString = daysNumberFormat.format(days);

    String _temp0 = intl.Intl.pluralLogic(
      days,
      locale: localeName,
      other: '$daysString days',
      one: '1 day',
    );
    return 'Keep chat messages for only $_temp0?';
  }

  @override
  String get adminRetentionSureText =>
      'Older ones are soon deleted from the server, and choosing a longer time later does not bring them back.';

  @override
  String get adminRetentionShorter => 'Shorten';

  @override
  String get adminRetentionUnknown =>
      'How long your server allows is not known yet. There is more to choose from once the phone reaches it.';

  @override
  String adminHistoryText(String mode) {
    String _temp0 = intl.Intl.selectLogic(mode, {
      'open': 'Those that have not expired. They always see the announcements and the group files. What was sent before you turn this off, the server still lets new members read, but U社 does not show it.',
      'other': 'Those that have not expired. They always see the announcements and the group files.',
    });
    return '$_temp0';
  }

  @override
  String get adminUploads => 'Members can upload group files';

  @override
  String get adminUploadsText =>
      'When this is off, only the owner and the admins can.';

  @override
  String get adminChannels => 'Channels';

  @override
  String get adminChannelsRowText => 'Add, rename, sort and delete them';

  @override
  String get adminChannelsText =>
      'Tap a channel to rename or delete it. Drag it by the handle on the right to move it: the order is the same for all members.';

  @override
  String get adminChannelAdd => 'Add a channel';

  @override
  String get adminChannelAddText =>
      'Every member joins it by itself. The name of a channel is not encrypted.';

  @override
  String get adminChannelAddNow => 'Add';

  @override
  String get adminChannelAdded => 'Channel added';

  @override
  String adminLimitChannels(int max) {
    final intl.NumberFormat maxNumberFormat = intl.NumberFormat.decimalPattern(
      localeName,
    );
    final String maxString = maxNumberFormat.format(max);

    return 'There are $maxString channels, which is the most that the server allows.';
  }

  @override
  String get adminChannel => 'Channel settings';

  @override
  String get adminChannelField => 'Name of the channel';

  @override
  String get adminChannelTwice => 'There is already a channel with this name';

  @override
  String adminChannelStays(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'announcement':
          'The announcements cannot be deleted, only renamed and moved.',
      'other': 'The group files cannot be deleted, only renamed and moved.',
    });
    return '$_temp0';
  }

  @override
  String get adminChannelDelete => 'Delete the channel';

  @override
  String adminChannelDeleteSure(String name) {
    return 'Delete the channel “$name”?';
  }

  @override
  String get adminChannelDeleteText =>
      'Its messages are deleted from the server with it and cannot be brought back, and no member can see them any more.';

  @override
  String get adminChannelDeleteNow => 'Delete';

  @override
  String get adminChannelDeleted => 'Channel deleted';

  @override
  String get adminChannelGone => 'This channel is gone';

  @override
  String get adminListing => 'Public directory';

  @override
  String get adminListingOn => 'Listed';

  @override
  String get adminListingOff => 'Not listed';

  @override
  String get adminListingRefused => 'Refused';

  @override
  String get adminListingText =>
      'Once it is listed, anybody can find it on the Communities page and see its name, description, interest and tags. None of that is encrypted.';

  @override
  String get adminListingSlow =>
      'The directory takes a while to update, and its operator reviews some entries first.';

  @override
  String get adminListingCategory => 'Interest';

  @override
  String get adminListingCategoryNone =>
      'The interests have not been loaded yet. They show up here by themselves once the phone is online.';

  @override
  String get adminListingTags => 'Tags (1 to 5)';

  @override
  String get adminListingTagField => 'Add a tag';

  @override
  String get adminListingTagAdd => 'Add';

  @override
  String get adminListingTagOff => 'Remove this tag';

  @override
  String get adminListingTagTwice => 'This tag is there already';

  @override
  String get adminListingLang => 'Main language';

  @override
  String get adminAnswerWait => 'Waiting for the directory';

  @override
  String get adminAnswerWaitText =>
      'It usually answers within seconds. This page updates by itself.';

  @override
  String get adminAnswerTaken => 'The directory has taken it';

  @override
  String get adminAnswerTakenText =>
      'Its operator reviews some communities first. People can find those only after that.';

  @override
  String get adminAnswerNone => 'The directory cannot be reached';

  @override
  String get adminAnswerNoneText =>
      'The server tries again by itself. You do not have to list the community again.';

  @override
  String get adminAnswerUnreachable =>
      'The directory could not get the details';

  @override
  String get adminAnswerUnreachableText =>
      'The server tries again by itself. You do not have to list the community again. If this goes on, tell the operator of your server.';

  @override
  String get adminAnswerRefused => 'The directory does not take this community';

  @override
  String get adminAnswerRemoved =>
      'The operator of the directory has removed it, so nobody can find it there.';

  @override
  String adminAnswerRemovedBy(String directory) {
    return 'The operator of the directory has removed it, so nobody can find it there. If you disagree, or have put it right, ask the operator of $directory to look at it again. If you do not know how to reach them, ask the operator of your server.';
  }

  @override
  String get adminAnswerRemovedAsk =>
      'The operator of the directory has removed it, so nobody can find it there. Ask the operator of your server for the reason.';

  @override
  String get adminAnswerServer =>
      'The directory takes no communities of this server, so nobody can find it there. Ask the operator of your server for the reason.';

  @override
  String get adminAnswerInvite =>
      'The directory only takes communities that people can join or ask to join.';

  @override
  String get adminAnswerOther =>
      'Changing the details does not help. Ask the operator of your server for the reason.';

  @override
  String adminAnswerSince(String time) {
    return 'It has been like this since $time.';
  }

  @override
  String get adminAnswerStill => 'It may still be in the directory';

  @override
  String get adminAnswerStillText =>
      'The directory does not know yet that the community is not listed any more, and until then people may find it. The server keeps telling the directory by itself.';

  @override
  String get adminAnswerNoDirectory => 'This server has no public directory';

  @override
  String get adminAnswerNoDirectoryText =>
      'Nobody can find the community there, even if you list it. If you want that, tell the operator of your server.';

  @override
  String get adminAnswerUnknown =>
      'It is not known yet whether the directory has taken the community. That shows up here by itself once the phone is online.';

  @override
  String adminLanguage(String tag) {
    String _temp0 = intl.Intl.selectLogic(tag, {
      'zhHans': 'Chinese (simplified)',
      'zhHant': 'Chinese (traditional)',
      'en': 'English',
      'ja': 'Japanese',
      'ko': 'Korean',
      'es': 'Spanish',
      'fr': 'French',
      'de': 'German',
      'pt': 'Portuguese',
      'ru': 'Russian',
      'ar': 'Arabic',
      'vi': 'Vietnamese',
      'th': 'Thai',
      'id': 'Indonesian',
      'other': '$tag',
    });
    return '$_temp0';
  }

  @override
  String get adminList => 'List it';

  @override
  String get adminListed => 'Listed';

  @override
  String get adminUnlist => 'Take it out of the directory';

  @override
  String get adminUnlistSure => 'Take the community out of the directory?';

  @override
  String get adminUnlistText =>
      'Once the directory has updated, people cannot find it there any more. Those with the link or the QR code still can.';

  @override
  String get adminUnlisted => 'Taken out of the directory';

  @override
  String get adminTransfer => 'Hand the community over';

  @override
  String get adminTransferRowText => 'Make another member the owner';

  @override
  String get adminTransferText =>
      'Afterwards you are an ordinary member. You can no longer manage the community or take it back: only the new owner can hand it to you again.';

  @override
  String adminTransferWho(String server) {
    return 'Tap a member to hand it to them. That works only for accounts on $server, because a community stays with the server of its owner.';
  }

  @override
  String get adminTransferNone => 'There is nobody to hand it to';

  @override
  String adminTransferNoneText(String server) {
    return 'That works only for members with an account on $server, because a community stays with the server of its owner.';
  }

  @override
  String adminTransferSure(String name) {
    return 'Hand the community to $name?';
  }

  @override
  String get adminTransferNow => 'Hand it over';

  @override
  String adminTransferred(String name) {
    return '$name is the owner now';
  }

  @override
  String get adminDissolve => 'Dissolve the community';

  @override
  String get adminDissolveOver => 'This cannot be undone';

  @override
  String get adminDissolveText =>
      'Everybody is taken out, the channels are closed, and the messages and group files on the server are deleted. If the community is in the directory, it leaves it. What the members have on their phones stays.';

  @override
  String get adminDissolveAppeal =>
      'If you want to appeal, do not dissolve it yourself: an appeal cannot bring a dissolved community back.';

  @override
  String get adminDissolveKnow => 'I know that this cannot be undone';

  @override
  String get adminClosingTitle => 'Why it is being closed';

  @override
  String get adminClosingSince => 'Closing since';

  @override
  String get adminClosingAppeal => 'You can appeal';

  @override
  String adminClosingAppealOfficial(String until) {
    return 'Write to us before $until. After that, the community is dissolved and cannot be brought back. If your appeal succeeds, everything is as it was before. The address and what to write are on our website.';
  }

  @override
  String adminClosingAppealOwn(String until) {
    return 'We do not run this server, so ask its operator before $until. After that, the community is dissolved and cannot be brought back. If your appeal succeeds, everything is as it was before.';
  }

  @override
  String get adminClosingAppealKeep =>
      'Do not dissolve the community yourself before then: an appeal cannot bring a dissolved community back.';

  @override
  String get adminAppealHow => 'Reasons and how to appeal';

  @override
  String get adminClosingOver => 'It is not being closed any more';

  @override
  String get adminClosingOverText =>
      'The operator of its server has called it off. The community works as before.';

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
