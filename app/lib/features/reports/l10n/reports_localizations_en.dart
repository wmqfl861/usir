// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'reports_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class ReportsLocalizationsEn extends ReportsLocalizations {
  ReportsLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get reportsReport => 'Report';

  @override
  String reportsMember(String name) {
    return 'Report $name';
  }

  @override
  String get reportsMessage => 'Report this message';

  @override
  String get reportsFile => 'Report this file';

  @override
  String get reportsChoose => 'Choose the reason that fits best.';

  @override
  String get reportsSpam => 'Spam or advertising';

  @override
  String get reportsScam => 'Fraud';

  @override
  String get reportsHarassment => 'Harassment or insults';

  @override
  String get reportsHate => 'Hatred or discrimination';

  @override
  String get reportsViolence => 'Violence or threats';

  @override
  String get reportsSexual => 'Sexual content';

  @override
  String get reportsMinors => 'Harm to minors';

  @override
  String get reportsIllegal => 'Something else that is illegal';

  @override
  String get reportsImpersonation => 'Posing as somebody else';

  @override
  String get reportsOther => 'Something else';

  @override
  String get reportsToAdmins => 'Report to the owner and admins';

  @override
  String get reportsToAdminsText =>
      'They can see that it comes from you. Whoever you report does not get it.';

  @override
  String get reportsNamesMessage =>
      'The report only names the message and does not contain it. They can look at it in the channel.';

  @override
  String get reportsReason => 'Reason';

  @override
  String get reportsComment => 'Comment (optional)';

  @override
  String get reportsWhat => 'Comment';

  @override
  String get reportsRecipients => 'Goes to';

  @override
  String get reportsComma => ', ';

  @override
  String get reportsSend => 'Send report';

  @override
  String get reportsNobody => 'Nobody can get this report';

  @override
  String get reportsNobodyText =>
      'Apart from you and whoever you report, this community has no owner or admin. You can block them, or leave the community.';

  @override
  String get reportsNobodyOwner =>
      'You are the owner, and the community has no admins. You can deal with it yourself: on the page about a member you can mute, remove or ban them.';

  @override
  String get reportsTooMany =>
      'You have sent too many reports in this community within a day. Try again tomorrow.';

  @override
  String get reportsNotFound =>
      'Whoever or whatever you report cannot be found. They may have left, or the message may have been taken back.';

  @override
  String reportsCommunity(String name) {
    return 'Report the community $name';
  }

  @override
  String get reportsCommunityRow => 'Report this community';

  @override
  String get reportsCommunityRowText => 'To the operators of the servers';

  @override
  String get reportsWhole =>
      'This reports the whole community. To report one person or one message, open the page about that person, or press and hold the message.';

  @override
  String get reportsInstead =>
      'You can also report the community to the operators of the servers instead.';

  @override
  String get reportsToOperators => 'Report to the operators';

  @override
  String get reportsMessages => 'Messages to include (optional)';

  @override
  String get reportsChooseMessages => 'Choose messages';

  @override
  String get reportsNoneChosen => 'None';

  @override
  String reportsChosen(int count) {
    return '$count';
  }

  @override
  String get reportsReadChosen =>
      'The operators can read the messages that you choose, with the pictures, voice messages and files in them. They cannot read any others, not even those sent right before or after.';

  @override
  String get reportsReadChat =>
      'The operators can read the messages that you choose, with the pictures, voice messages and files in them. Of those that the server does not have, such as ones sent directly or expired, they only see the file names. They cannot read any others, not even those sent right before or after.';

  @override
  String get reportsReadOpen =>
      'Nothing in this community is encrypted, so the operators of its servers can read it anyway. Choose a few messages to show them which ones you mean.';

  @override
  String get reportsNote => 'Include their note';

  @override
  String reportsNoteText(String note) {
    return 'They wrote: “$note”';
  }

  @override
  String get reportsReadNote =>
      'The operators can read the note. No server keeps it, so nobody can confirm that they wrote it, and the operators know that.';

  @override
  String get reportsOwnOperator => 'The operator of your server';

  @override
  String reportsOwnOperatorText(String server) {
    return '$server. Can see that it comes from you.';
  }

  @override
  String get reportsCommunityOperator =>
      'The operator of the community’s server';

  @override
  String get reportsPeerOperator => 'The operator of their server';

  @override
  String reportsPeerOperatorText(String server) {
    return '$server. Can tell that it was you, because only the two of you are in the chat.';
  }

  @override
  String get reportsProject => 'The U社 project';

  @override
  String reportsSeesServer(String server, String own) {
    return '$server. Can only see that it comes from $own. If few people use that server, they can guess that it was you.';
  }

  @override
  String reportsProjectText(String own) {
    return 'The community is listed in the public directory, and the project can take it off. Can only see that it comes from $own. If few people use that server, they can guess that it was you.';
  }

  @override
  String get reportsForwardCommunity =>
      'Also send it to the community’s server';

  @override
  String get reportsForwardCommunityText =>
      'Its operator is often the owner of the community. Turn this off if they should not see it.';

  @override
  String get reportsForwardListed => 'The U社 project gets it in any case.';

  @override
  String get reportsForwardPeer => 'Also send it to their server';

  @override
  String get reportsForwardPeerText =>
      'Only its operator can suspend the other account. Turn this off if they should not see it.';

  @override
  String get reportsAdvice =>
      'The operators read it as it is. Leave out names, phone numbers and email addresses.';

  @override
  String get reportsTargetInvalid =>
      'Your server does not take this report: it cannot find the community or the chat.';

  @override
  String get reportsMessageDiffers =>
      'One of the messages is not the same on the server, or this phone does not have its key, so the report was not sent. Take that one out and try again.';

  @override
  String get reportsWhichOne => 'See which one';

  @override
  String get reportsTakeOut => 'Take it out';

  @override
  String get reportsRequestGone =>
      'The request or the note in it cannot be found any more. It may have been withdrawn. You can try again without the note.';

  @override
  String get reportsMessageGone =>
      'One of the messages that you chose cannot be found any more. Choose others and try again.';

  @override
  String get reportsTooManyMessages =>
      'A report can include up to 20 messages. Take some out and try again.';

  @override
  String get reportsTooManyToday =>
      'You have sent too many reports today. Try again tomorrow.';

  @override
  String get reportsSuspended =>
      'The operator of your server has suspended your account. You cannot send reports.';

  @override
  String get reportsNobodyKnows =>
      'The server did not answer, so the app does not know whether it has the report. It does no harm to send it again.';

  @override
  String get reportsChooseHint =>
      'Tap a message to choose it, up to 20. You cannot choose your own.';

  @override
  String reportsChosenOf(int count) {
    return '$count chosen, up to 20';
  }

  @override
  String get reportsChosenMost => 'You can choose up to 20';

  @override
  String get reportsNothingToChoose =>
      'This phone has no messages of this community';

  @override
  String get reportsSubmitted => 'Your report was sent';

  @override
  String reportsSubmittedText(String page) {
    return 'Later you can see on the Me tab, under $page, whether it was dealt with and whether action was taken.';
  }

  @override
  String get reportsNumber => 'Report number';

  @override
  String get reportsNumberText =>
      'To ask the operator about this report, give them the number.';

  @override
  String get reportsWentTo => 'Sent to';

  @override
  String get reportsIncluded => 'Messages included';

  @override
  String reportsVerified(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count messages checked',
      one: '1 message checked',
    );
    return '$_temp0';
  }

  @override
  String get reportsVerifiedText =>
      'The same as on the server. The operators can read the content.';

  @override
  String reportsUnverified(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count messages cannot be checked',
      one: '1 message cannot be checked',
    );
    return '$_temp0';
  }

  @override
  String get reportsUnverifiedText =>
      'Only your phone has it. The operators can read the text, but they only see the names of pictures, voice messages and files. They know that nobody else can confirm it.';

  @override
  String reportsFailed(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count messages did not pass the check',
      one: '1 message did not pass the check',
    );
    return '$_temp0';
  }

  @override
  String get reportsFailedText =>
      'Perhaps taken back since. The operators see what you pointed to, but not the content.';

  @override
  String reportsNotHeld(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count messages are no longer on the server',
      one: '1 message is no longer on the server',
    );
    return '$_temp0';
  }

  @override
  String get reportsNotHeldText =>
      'The operators see what you pointed to, but not the content.';

  @override
  String get reportsStillThere => 'The report does not stop them';

  @override
  String get reportsStillThereText =>
      'To get no more messages from them, block them.';

  @override
  String get reportsOperators => 'Reports to operators';

  @override
  String get reportsOperatorsNoneText =>
      'Reports that you send to the operators of servers are listed here, and whether they have been dealt with.';

  @override
  String get reportsOperatorsForgets =>
      'Some time after a report was dealt with, the server forgets who sent it. Then it is no longer listed here.';

  @override
  String get reportsOperatorsTooOld =>
      'Your server cannot say what came of your reports';

  @override
  String get reportsOperatorsTooOldText =>
      'Its version is too old. To find out, give the report number to its operator.';

  @override
  String reportsChatWith(String name) {
    return 'Private chat with $name';
  }

  @override
  String get reportsChatUnknown => 'A private chat';

  @override
  String reportsCommunityNamed(String name) {
    return 'Community $name';
  }

  @override
  String reportsCommunityOn(String server) {
    return 'Community on $server';
  }

  @override
  String get reportsNotHere => 'No longer on this phone';

  @override
  String get reportsUndecided => 'Not dealt with yet';

  @override
  String reportsUndecidedText(String server) {
    return 'The operator of $server has not dealt with this report yet. Once they have, it says so here.';
  }

  @override
  String get reportsActed => 'Action was taken';

  @override
  String reportsActedText(String server, String time) {
    return 'The operator of $server dealt with this report on $time. What they did concerns somebody else, so it is not told here.';
  }

  @override
  String get reportsNothingWrong => 'Nothing wrong was found';

  @override
  String reportsNothingWrongText(String server, String time) {
    return 'The operator of $server looked at this report on $time and found nothing against the rules.';
  }

  @override
  String get reportsLookedAt => 'Dealt with';

  @override
  String reportsLookedAtText(String server, String time) {
    return 'The operator of $server dealt with this report on $time. This version of the app does not know the outcome. Update the app to see it.';
  }

  @override
  String get reportsDisagree => 'Not satisfied with this?';

  @override
  String reportsDisagreeOwn(String server) {
    return 'Give the report number to the operator of $server and ask them to look again. We do not run that server.';
  }

  @override
  String get reportsDisagreeOfficial =>
      'Write to us with the report number, and we will look again. The address is on our website.';

  @override
  String get reportsDisagreeHow => 'How to appeal';

  @override
  String get reportsOthersDecide =>
      'The above is only what your server decided. The other operators decide for themselves, and you are not told what.';

  @override
  String get reportsMine => 'My reports';

  @override
  String get reportsMineText =>
      'Whom you reported here, and whether it arrived';

  @override
  String get reportsMineNone => 'No reports';

  @override
  String get reportsMineNoneText =>
      'Members and messages that you report in this community are listed here for 30 days.';

  @override
  String reportsMessageOf(String name) {
    return 'Message from $name';
  }

  @override
  String get reportsMessageUnknown => 'Message from an unknown sender';

  @override
  String get reportsOut => 'Sent';

  @override
  String get reportsOutText =>
      'No phone of theirs has confirmed it yet. This phone keeps sending it, for up to a week.';

  @override
  String get reportsNotOut => 'Not sent yet';

  @override
  String get reportsNotOutText =>
      'Once it is online, this phone sends it by itself, for up to a week.';

  @override
  String get reportsNotOutHeld =>
      'It cannot go to anybody yet. The reason is below.';

  @override
  String get reportsArrived => 'It has arrived';

  @override
  String get reportsArrivedText =>
      'The phone of at least one of them has it. The app does not know whether they have read it.';

  @override
  String get reportsUnanswered => 'Nobody confirmed it for a week';

  @override
  String get reportsUnansweredText =>
      'This phone no longer sends it. The owner and the admins may not have opened U社 for a long time.';

  @override
  String get reportsMinorsOperators => 'You can tell the operators as well';

  @override
  String get reportsMinorsOperatorsText =>
      'This report goes only to the owner and the admins. The operators of the servers should know about harm to minors, too: they can close a community and suspend accounts.';

  @override
  String get reportsAsks => 'Somebody did not get it: please have a look';

  @override
  String get reportsGoesTo => 'Recipients';

  @override
  String get reportsSent => 'Sent, not confirmed yet';

  @override
  String get reportsHasIt => 'Their phone has it';

  @override
  String get reportsHeldBack => 'Held back';

  @override
  String reportsHeldBackFrom(String name) {
    return 'Held back from $name';
  }

  @override
  String get reportsIdentityChanged =>
      'Their encryption identity is not the one that this phone remembers. They may have a new phone or have set up encryption again, or somebody may be posing as them. Find out first: they get the report once you confirm that it is them.';

  @override
  String get reportsIdentityLost =>
      'You had a private chat with them, but this phone does not remember their identity from then, for example because the chats were restored from the server. Find out first: they get the report once you confirm that it is them.';

  @override
  String get reportsIdentityNotSetUp =>
      'They have not set up encryption yet and cannot get reports. Once they have, this phone sends it by itself.';

  @override
  String get reportsIdentityUpdating =>
      'They are changing their key, which usually takes a few seconds. After that this phone sends it by itself.';

  @override
  String get reportsIdentityUnproven =>
      'They cannot prove their identity yet. Their app may not have been online to add the proof. Once it has, this phone sends the report by itself. Scanning the QR code on their phone in person works, too.';

  @override
  String get reportsIdentityWarning =>
      'The proof of their identity from the server is wrong. Somebody may be posing as them. They get the report once you have verified them by scanning the QR code on their phone in person.';

  @override
  String get reportsConfirmText =>
      'Once you confirm, the report goes to the identity that is there now. If you have not asked them yet, do not confirm.';

  @override
  String get reportsChangedAgain =>
      'Their identity has just changed again, and they did not get the report. Find out first, then confirm again.';

  @override
  String get reportsConfirmLater =>
      'This cannot be confirmed right now. Try again in a little while.';

  @override
  String get reportsForget => 'Delete this report';

  @override
  String get reportsForgetSure => 'Delete this report?';

  @override
  String get reportsForgetText =>
      'Only from this phone. Those who have it keep it.';

  @override
  String get reportsForgetPending =>
      'This phone stops sending it. Those who have it keep it.';

  @override
  String get reportsForgotten => 'Deleted';

  @override
  String get reportsReceived => 'Reports';

  @override
  String get reportsReceivedText => 'Members and messages that others reported';

  @override
  String reportsToDo(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count reports to deal with',
      one: '1 report to deal with',
    );
    return '$_temp0';
  }

  @override
  String get reportsOpen => 'To deal with';

  @override
  String get reportsDone => 'Dealt with';

  @override
  String get reportsReceivedNone => 'No reports';

  @override
  String get reportsReceivedNoneText =>
      'When members report somebody or a message, it is listed here for 30 days.';

  @override
  String reportsBy(String name) {
    return 'Reported by $name';
  }

  @override
  String reportsReasonWith(String reason, String comment) {
    return '$reason: $comment';
  }

  @override
  String get reportsReported => 'Reported';

  @override
  String get reportsReporter => 'Reported by';

  @override
  String get reportsDealHere =>
      'Tap the name to open the page about the member. There you can mute, remove or ban them.';

  @override
  String get reportsLeft => 'Left';

  @override
  String get reportsWhen => 'Reported on';

  @override
  String get reportsSeeMessage => 'See the message';

  @override
  String get reportsSeeFile => 'See the file';

  @override
  String reportsInChannel(String name) {
    return 'In the channel “$name”';
  }

  @override
  String get reportsChannelGone => 'The channel of the message was deleted';

  @override
  String get reportsReportedFile => 'Reported file';

  @override
  String get reportsFileGone => 'The file cannot be found';

  @override
  String get reportsFileGoneText =>
      'It may have been deleted, or it has not come to this phone yet.';

  @override
  String get reportsUnconfirmed => 'Only the reporter says so';

  @override
  String get reportsUnconfirmedText =>
      'Neither this phone nor the server has this message; it may have been taken back. That it was there and who sent it, only the reporter says.';

  @override
  String get reportsMarkDone => 'Mark as dealt with';

  @override
  String get reportsMarkedDone => 'Marked as dealt with';

  @override
  String get reportsMarkOpen => 'Mark as not dealt with';

  @override
  String get reportsMarkText =>
      'The owner and every admin get a copy of their own. The mark is only on this phone; nobody else sees it.';

  @override
  String get reportsGone => 'This report is no longer here';

  @override
  String get reportsGoneText => 'Reports stay on this phone for 30 days.';

  @override
  String get reportsWhyAsking => 'Asking the server why';

  @override
  String get reportsWhyReason => 'Reason';

  @override
  String get reportsWhyNone => 'The operator gave none. You can ask them.';
}
