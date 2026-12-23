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
      'Their encryption identity changed. They may have a new phone or have set up encryption again, or somebody may be posing as them. Find out first: they get the report once you confirm that it is them.';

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
}
