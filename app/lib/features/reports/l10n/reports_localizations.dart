// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'reports_localizations_en.dart';
import 'reports_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of ReportsLocalizations
/// returned by `ReportsLocalizations.of(context)`.
///
/// Applications need to include `ReportsLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/reports_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: ReportsLocalizations.localizationsDelegates,
///   supportedLocales: ReportsLocalizations.supportedLocales,
///   home: MyApplicationHome(),
/// );
/// ```
///
/// ## Update pubspec.yaml
///
/// Please make sure to update your pubspec.yaml to include the following
/// packages:
///
/// ```yaml
/// dependencies:
///   # Internationalization support.
///   flutter_localizations:
///     sdk: flutter
///   intl: any # Use the pinned version from flutter_localizations
///
///   # Rest of dependencies
/// ```
///
/// ## iOS Applications
///
/// iOS applications define key application metadata, including supported
/// locales, in an Info.plist file that is built into the application bundle.
/// To configure the locales supported by your app, you’ll need to edit this
/// file.
///
/// First, open your project’s ios/Runner.xcworkspace Xcode workspace file.
/// Then, in the Project Navigator, open the Info.plist file under the Runner
/// project’s Runner folder.
///
/// Next, select the Information Property List item, select Add Item from the
/// Editor menu, then select Localizations from the pop-up menu.
///
/// Select and expand the newly-created Localizations item then, for each
/// locale your application supports, add a new item and select the locale
/// you wish to add from the pop-up menu in the Value field. This list should
/// be consistent with the languages listed in the ReportsLocalizations.supportedLocales
/// property.
abstract class ReportsLocalizations {
  ReportsLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static ReportsLocalizations of(BuildContext context) {
    return Localizations.of<ReportsLocalizations>(
      context,
      ReportsLocalizations,
    )!;
  }

  static const LocalizationsDelegate<ReportsLocalizations> delegate =
      _ReportsLocalizationsDelegate();

  /// A list of this localizations delegate along with the default localizations
  /// delegates.
  ///
  /// Returns a list of localizations delegates containing this delegate along with
  /// GlobalMaterialLocalizations.delegates.
  ///
  /// Additional delegates can be added by appending to this list in
  /// MaterialApp. This list does not have to be used at all if a custom list
  /// of delegates is preferred or required.
  static const List<LocalizationsDelegate<dynamic>> localizationsDelegates =
      <LocalizationsDelegate<dynamic>>[
        delegate,
        ...GlobalMaterialLocalizations.delegates,
      ];

  /// A list of this localizations delegate's supported locales.
  static const List<Locale> supportedLocales = <Locale>[
    Locale('en'),
    Locale('zh'),
  ];

  /// Menu item at a message or a group file, and row on the page about a member. Opens the page that reports them to the owner and admins of the community. Also the title of the page with one report that the owner or an admin got.
  ///
  /// In zh, this message translates to:
  /// **'举报'**
  String get reportsReport;

  /// Heading of the page on which the user chooses why they report a member.
  ///
  /// In zh, this message translates to:
  /// **'举报“{name}”'**
  String reportsMember(String name);

  /// Heading of the page on which the user chooses why they report a message.
  ///
  /// In zh, this message translates to:
  /// **'举报这条消息'**
  String get reportsMessage;

  /// Heading of the page on which the user chooses why they report a group file.
  ///
  /// In zh, this message translates to:
  /// **'举报这个文件'**
  String get reportsFile;

  /// Below the heading of the page on which the user chooses why they report somebody or something.
  ///
  /// In zh, this message translates to:
  /// **'选一个最接近的原因。'**
  String get reportsChoose;

  /// A reason for a report.
  ///
  /// In zh, this message translates to:
  /// **'垃圾广告、刷屏'**
  String get reportsSpam;

  /// A reason for a report.
  ///
  /// In zh, this message translates to:
  /// **'诈骗'**
  String get reportsScam;

  /// A reason for a report.
  ///
  /// In zh, this message translates to:
  /// **'骚扰、辱骂'**
  String get reportsHarassment;

  /// A reason for a report: hatred of a group of people.
  ///
  /// In zh, this message translates to:
  /// **'仇恨、歧视'**
  String get reportsHate;

  /// A reason for a report.
  ///
  /// In zh, this message translates to:
  /// **'暴力、威胁'**
  String get reportsViolence;

  /// A reason for a report.
  ///
  /// In zh, this message translates to:
  /// **'色情内容'**
  String get reportsSexual;

  /// A reason for a report: anything that sexualises or endangers minors.
  ///
  /// In zh, this message translates to:
  /// **'伤害未成年人'**
  String get reportsMinors;

  /// A reason for a report.
  ///
  /// In zh, this message translates to:
  /// **'其他违法内容'**
  String get reportsIllegal;

  /// A reason for a report: somebody poses as another person or community.
  ///
  /// In zh, this message translates to:
  /// **'冒充别人'**
  String get reportsImpersonation;

  /// A reason for a report. Also stands for a reason that this version of the app does not know.
  ///
  /// In zh, this message translates to:
  /// **'其他'**
  String get reportsOther;

  /// Heading of the page on which the user sends a report to the owner and admins of the community.
  ///
  /// In zh, this message translates to:
  /// **'交给群主和管理员'**
  String get reportsToAdmins;

  /// Below reportsToAdmins.
  ///
  /// In zh, this message translates to:
  /// **'他们看得到是你举报的。被举报的人不会收到。'**
  String get reportsToAdminsText;

  /// Below reportsToAdminsText, when the report is about a message or a file.
  ///
  /// In zh, this message translates to:
  /// **'举报里只写明是哪条消息，不带消息的内容。他们自己到频道里看。'**
  String get reportsNamesMessage;

  /// Name of the row with the reason of a report.
  ///
  /// In zh, this message translates to:
  /// **'原因'**
  String get reportsReason;

  /// Label of the field for what the user adds to a report.
  ///
  /// In zh, this message translates to:
  /// **'说明（可以不写）'**
  String get reportsComment;

  /// Title above what somebody added to a report.
  ///
  /// In zh, this message translates to:
  /// **'说明'**
  String get reportsWhat;

  /// Title above the names of those who will get the report.
  ///
  /// In zh, this message translates to:
  /// **'会交给'**
  String get reportsRecipients;

  /// Goes between two names in a list.
  ///
  /// In zh, this message translates to:
  /// **'、'**
  String get reportsComma;

  /// Button that sends the report.
  ///
  /// In zh, this message translates to:
  /// **'提交举报'**
  String get reportsSend;

  /// In place of the reasons when the community has no owner or admin besides the user and whoever they report.
  ///
  /// In zh, this message translates to:
  /// **'没有人能收到这份举报'**
  String get reportsNobody;

  /// Explains reportsNobody.
  ///
  /// In zh, this message translates to:
  /// **'除了你和被举报的人，这个社群没有别的群主和管理员。你可以拉黑对方，或者退出这个社群。'**
  String get reportsNobodyText;

  /// Explains reportsNobody to the owner of the community.
  ///
  /// In zh, this message translates to:
  /// **'你是群主，这个社群没有别的管理员。你可以自己处理：在成员资料里能禁言、移出和拉黑。'**
  String get reportsNobodyOwner;

  /// Error after the user sent a report.
  ///
  /// In zh, this message translates to:
  /// **'你一天里在这个社群举报了太多次。过一天再试。'**
  String get reportsTooMany;

  /// Error on the pages that report a member or a message.
  ///
  /// In zh, this message translates to:
  /// **'找不到被举报的人或消息了，可能刚刚离开或者撤回。'**
  String get reportsNotFound;

  /// Row on the page about a community, and title of the page that it opens: the reports that the user sent to the owner and admins.
  ///
  /// In zh, this message translates to:
  /// **'我的举报'**
  String get reportsMine;

  /// Explains reportsMine.
  ///
  /// In zh, this message translates to:
  /// **'你在这里举报过谁，送到了没有'**
  String get reportsMineText;

  /// On the page of reportsMine while there are none.
  ///
  /// In zh, this message translates to:
  /// **'没有举报'**
  String get reportsMineNone;

  /// Below reportsMineNone.
  ///
  /// In zh, this message translates to:
  /// **'你在这个社群举报的人和消息会列在这里，留 30 天。'**
  String get reportsMineNoneText;

  /// What a report is about, in a list of reports.
  ///
  /// In zh, this message translates to:
  /// **'“{name}”的消息'**
  String reportsMessageOf(String name);

  /// What a report is about, in a list of reports, when nobody vouches for who sent the message.
  ///
  /// In zh, this message translates to:
  /// **'不知道是谁发的消息'**
  String get reportsMessageUnknown;

  /// How far a report of the user's is: it went out, and no phone has confirmed it yet.
  ///
  /// In zh, this message translates to:
  /// **'已经发出'**
  String get reportsOut;

  /// Explains reportsOut.
  ///
  /// In zh, this message translates to:
  /// **'还没有人的手机确认收到。这台手机会接着送，最多一个星期。'**
  String get reportsOutText;

  /// How far a report of the user's is, as a whole or to one person.
  ///
  /// In zh, this message translates to:
  /// **'还没有送出去'**
  String get reportsNotOut;

  /// Explains reportsNotOut.
  ///
  /// In zh, this message translates to:
  /// **'连上网以后，这台手机会自己送，最多一个星期。'**
  String get reportsNotOutText;

  /// Explains reportsNotOut when the report is held back from everybody.
  ///
  /// In zh, this message translates to:
  /// **'现在还不能交给任何人，原因在下面。'**
  String get reportsNotOutHeld;

  /// How far a report of the user's is: the phone of at least one of the recipients has it.
  ///
  /// In zh, this message translates to:
  /// **'已经送到'**
  String get reportsArrived;

  /// Explains reportsArrived.
  ///
  /// In zh, this message translates to:
  /// **'至少有一个人的手机收到了。对方看过没有，App 不知道。'**
  String get reportsArrivedText;

  /// How far a report of the user's is.
  ///
  /// In zh, this message translates to:
  /// **'一个星期没有人确认收到'**
  String get reportsUnanswered;

  /// Explains reportsUnanswered.
  ///
  /// In zh, this message translates to:
  /// **'这台手机不再送了。群主和管理员可能很久没有打开 U社。'**
  String get reportsUnansweredText;

  /// Below a report in the list of the user's: it is held back from somebody whom the user has to confirm first.
  ///
  /// In zh, this message translates to:
  /// **'有人没有收到，要你看一下'**
  String get reportsAsks;

  /// Title above the names of those for whom a report of the user's is.
  ///
  /// In zh, this message translates to:
  /// **'交给谁'**
  String get reportsGoesTo;

  /// How far a report is to one person.
  ///
  /// In zh, this message translates to:
  /// **'已送出，还没有确认收到'**
  String get reportsSent;

  /// How far a report is to one person.
  ///
  /// In zh, this message translates to:
  /// **'手机收到了'**
  String get reportsHasIt;

  /// How far a report is to one person: this phone cannot be sure who they are.
  ///
  /// In zh, this message translates to:
  /// **'没有交给对方'**
  String get reportsHeldBack;

  /// Title of a warning on the page about a report of the user's.
  ///
  /// In zh, this message translates to:
  /// **'没有交给“{name}”'**
  String reportsHeldBackFrom(String name);

  /// Below reportsHeldBackFrom.
  ///
  /// In zh, this message translates to:
  /// **'对方的加密身份变了。可能是换了手机，或者重新设置了加密，也可能有人在冒充。先想办法问清楚，你确认以后才会交给对方。'**
  String get reportsIdentityChanged;

  /// Below reportsHeldBackFrom.
  ///
  /// In zh, this message translates to:
  /// **'你和对方私聊过，可是这台手机不记得对方当时的身份，比如聊天是从服务器恢复的。先想办法问清楚，你确认以后才会交给对方。'**
  String get reportsIdentityLost;

  /// Below reportsHeldBackFrom.
  ///
  /// In zh, this message translates to:
  /// **'对方还没有设置好加密，收不了举报。对方设好以后，这台手机会自己送过去。'**
  String get reportsIdentityNotSetUp;

  /// Below reportsHeldBackFrom.
  ///
  /// In zh, this message translates to:
  /// **'对方正在更换密钥，一般几秒钟就好。之后这台手机会自己送过去。'**
  String get reportsIdentityUpdating;

  /// Below reportsHeldBackFrom.
  ///
  /// In zh, this message translates to:
  /// **'对方还拿不出身份证明，可能是对方的 App 还没有联网补上。补上以后，这台手机会自己送过去。当面扫对方手机上的二维码核对也可以。'**
  String get reportsIdentityUnproven;

  /// Below reportsHeldBackFrom.
  ///
  /// In zh, this message translates to:
  /// **'服务器给出的身份证明不对，有人可能在冒充对方。当面扫对方手机上的二维码，核对通过以后才会交给对方。'**
  String get reportsIdentityWarning;

  /// In the question whether an identity is that of the person, before a report goes to them.
  ///
  /// In zh, this message translates to:
  /// **'确认以后，这份举报会交给现在的这个身份。还没有问过，就先不要确认。'**
  String get reportsConfirmText;

  /// Error after the user confirmed the identity of somebody who should get a report.
  ///
  /// In zh, this message translates to:
  /// **'刚才对方的身份又变了，举报还没有交给对方。问清楚以后再确认一次。'**
  String get reportsChangedAgain;

  /// Error after the user confirmed the identity of somebody who should get a report.
  ///
  /// In zh, this message translates to:
  /// **'现在还不能确认，过一会儿再试。'**
  String get reportsConfirmLater;

  /// Button on the page about a report of the user's.
  ///
  /// In zh, this message translates to:
  /// **'删除这份举报'**
  String get reportsForget;

  /// Title of the question after reportsForget.
  ///
  /// In zh, this message translates to:
  /// **'删除这份举报？'**
  String get reportsForgetSure;

  /// Explains reportsForgetSure.
  ///
  /// In zh, this message translates to:
  /// **'只从这台手机上删除，已经收到的人那里还有。'**
  String get reportsForgetText;

  /// Explains reportsForgetSure while the report is still on its way.
  ///
  /// In zh, this message translates to:
  /// **'这台手机不再送它。已经收到的人那里还有。'**
  String get reportsForgetPending;

  /// Shown for a moment after the user deleted a report of theirs.
  ///
  /// In zh, this message translates to:
  /// **'已删除'**
  String get reportsForgotten;

  /// Row on the page that manages a community, and title of the page that it opens: what members reported to the owner and admins.
  ///
  /// In zh, this message translates to:
  /// **'收到的举报'**
  String get reportsReceived;

  /// Explains reportsReceived.
  ///
  /// In zh, this message translates to:
  /// **'成员举报的人和消息'**
  String get reportsReceivedText;

  /// What screen readers say for the number at reportsReceived.
  ///
  /// In zh, this message translates to:
  /// **'{count} 份举报没有处理'**
  String reportsToDo(int count);

  /// Heading above the reports that the user has not dealt with.
  ///
  /// In zh, this message translates to:
  /// **'没有处理'**
  String get reportsOpen;

  /// Heading above the reports that the user has dealt with.
  ///
  /// In zh, this message translates to:
  /// **'处理完了'**
  String get reportsDone;

  /// On the page of reportsReceived while there are none.
  ///
  /// In zh, this message translates to:
  /// **'没有举报'**
  String get reportsReceivedNone;

  /// Below reportsReceivedNone.
  ///
  /// In zh, this message translates to:
  /// **'成员举报别人或者消息以后，会列在这里，留 30 天。'**
  String get reportsReceivedNoneText;

  /// Below a report in the list of reportsReceived.
  ///
  /// In zh, this message translates to:
  /// **'“{name}”举报的'**
  String reportsBy(String name);

  /// In the list of reportsReceived: why somebody was reported and the start of what the reporter added.
  ///
  /// In zh, this message translates to:
  /// **'{reason}：{comment}'**
  String reportsReasonWith(String reason, String comment);

  /// Title above the member and the message that a report is about.
  ///
  /// In zh, this message translates to:
  /// **'被举报的'**
  String get reportsReported;

  /// Title above the member who sent a report to the owner and admins.
  ///
  /// In zh, this message translates to:
  /// **'举报人'**
  String get reportsReporter;

  /// Below the member whom a report is about.
  ///
  /// In zh, this message translates to:
  /// **'点名字打开成员资料，在那里可以禁言、移出或者拉黑。'**
  String get reportsDealHere;

  /// Mark at somebody in a report who is no longer in the community.
  ///
  /// In zh, this message translates to:
  /// **'已离开'**
  String get reportsLeft;

  /// Name of the row with the time at which a report was sent.
  ///
  /// In zh, this message translates to:
  /// **'举报时间'**
  String get reportsWhen;

  /// Row on the page about a report that opens the channel at the reported message.
  ///
  /// In zh, this message translates to:
  /// **'看这条消息'**
  String get reportsSeeMessage;

  /// Row on the page about a report that opens the reported group file.
  ///
  /// In zh, this message translates to:
  /// **'看这个文件'**
  String get reportsSeeFile;

  /// Below reportsSeeMessage.
  ///
  /// In zh, this message translates to:
  /// **'在频道“{name}”里'**
  String reportsInChannel(String name);

  /// In place of reportsSeeMessage when the owner deleted the channel.
  ///
  /// In zh, this message translates to:
  /// **'消息所在的频道已经删除了'**
  String get reportsChannelGone;

  /// Title of the page with a group file that was reported.
  ///
  /// In zh, this message translates to:
  /// **'被举报的文件'**
  String get reportsReportedFile;

  /// On the page of reportsReportedFile when the file is not among the group files.
  ///
  /// In zh, this message translates to:
  /// **'找不到这个文件了'**
  String get reportsFileGone;

  /// Below reportsFileGone.
  ///
  /// In zh, this message translates to:
  /// **'可能已经删除，或者还没有传到这台手机上。'**
  String get reportsFileGoneText;

  /// Warning on the page about a report: neither the phone nor the server has the reported message.
  ///
  /// In zh, this message translates to:
  /// **'只有举报人这么说'**
  String get reportsUnconfirmed;

  /// Explains reportsUnconfirmed.
  ///
  /// In zh, this message translates to:
  /// **'这台手机和服务器上都找不到这条消息，可能已经撤回。有没有这条消息，是谁发的，都只有举报人这么说。'**
  String get reportsUnconfirmedText;

  /// Button on the page about a report that the user got.
  ///
  /// In zh, this message translates to:
  /// **'标为处理完'**
  String get reportsMarkDone;

  /// Shown for a moment after reportsMarkDone.
  ///
  /// In zh, this message translates to:
  /// **'已标为处理完'**
  String get reportsMarkedDone;

  /// Button on the page about a report that the user had marked as dealt with.
  ///
  /// In zh, this message translates to:
  /// **'改回没有处理'**
  String get reportsMarkOpen;

  /// Below reportsMarkDone and reportsMarkOpen.
  ///
  /// In zh, this message translates to:
  /// **'群主和每个管理员都各自收到一份。这个标记只在这台手机上，别人看不到。'**
  String get reportsMarkText;

  /// In place of a report that is off the list.
  ///
  /// In zh, this message translates to:
  /// **'这份举报已经不在这里了'**
  String get reportsGone;

  /// Below reportsGone.
  ///
  /// In zh, this message translates to:
  /// **'举报留 30 天，之后从这台手机上删除。'**
  String get reportsGoneText;
}

class _ReportsLocalizationsDelegate
    extends LocalizationsDelegate<ReportsLocalizations> {
  const _ReportsLocalizationsDelegate();

  @override
  Future<ReportsLocalizations> load(Locale locale) {
    return SynchronousFuture<ReportsLocalizations>(
      lookupReportsLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_ReportsLocalizationsDelegate old) => false;
}

ReportsLocalizations lookupReportsLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return ReportsLocalizationsEn();
    case 'zh':
      return ReportsLocalizationsZh();
  }

  throw FlutterError(
    'ReportsLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
