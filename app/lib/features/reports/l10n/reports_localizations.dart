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

  /// Heading of the page on which the user chooses why they report a whole community to the operators of the servers.
  ///
  /// In zh, this message translates to:
  /// **'举报社群“{name}”'**
  String reportsCommunity(String name);

  /// Row on the pages about a community, and button on the page about a report that nobody answered. Opens the page that reports the community to the operators of the servers.
  ///
  /// In zh, this message translates to:
  /// **'举报这个社群'**
  String get reportsCommunityRow;

  /// Explains reportsCommunityRow.
  ///
  /// In zh, this message translates to:
  /// **'交给服务器的运营者'**
  String get reportsCommunityRowText;

  /// Below the reasons on the page on which a member reports the community.
  ///
  /// In zh, this message translates to:
  /// **'这里举报的是整个社群。只想举报某个人或者某条消息，就打开那个人的资料，或者长按那条消息。'**
  String get reportsWhole;

  /// Goes after reportsNobodyText and reportsUnansweredText, above a button with reportsCommunityRow.
  ///
  /// In zh, this message translates to:
  /// **'你也可以改向服务器的运营者举报这个社群。'**
  String get reportsInstead;

  /// Heading of the page on which the user sends a report to the operators of the servers.
  ///
  /// In zh, this message translates to:
  /// **'交给服务器的运营者'**
  String get reportsToOperators;

  /// Title above the row with which the user picks messages that go with the report.
  ///
  /// In zh, this message translates to:
  /// **'附上的消息（可以不选）'**
  String get reportsMessages;

  /// Row that opens the page on which the user picks messages that go with a report, and title of that page.
  ///
  /// In zh, this message translates to:
  /// **'选消息'**
  String get reportsChooseMessages;

  /// At reportsChooseMessages: the user has not picked any.
  ///
  /// In zh, this message translates to:
  /// **'没有选'**
  String get reportsNoneChosen;

  /// At reportsChooseMessages: how many messages the user has picked.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条'**
  String reportsChosen(int count);

  /// Below reportsChooseMessages where the messages are end-to-end encrypted.
  ///
  /// In zh, this message translates to:
  /// **'运营者会看到你选的这几条，和其中的图片、语音、文件。别的消息他们看不到，前后紧挨着的也看不到。'**
  String get reportsReadChosen;

  /// Below reportsChooseMessages in a private chat, some messages of which only the phone may have.
  ///
  /// In zh, this message translates to:
  /// **'运营者会看到你选的这几条，和其中的图片、语音、文件。服务器上没有的，比如两台手机直连的、已经到期的，图片、语音和文件只看得到文件名。别的消息他们看不到，前后紧挨着的也看不到。'**
  String get reportsReadChat;

  /// Below reportsChooseMessages in a community where nothing is encrypted.
  ///
  /// In zh, this message translates to:
  /// **'这个社群的内容不加密，服务器的运营者本来就看得到。选出几条，他们就知道你说的是哪些。'**
  String get reportsReadOpen;

  /// Switch on the page that sends a report about a request for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'附上对方的附言'**
  String get reportsNote;

  /// Below reportsNote: the start of what the other person wrote.
  ///
  /// In zh, this message translates to:
  /// **'对方写的是：“{note}”'**
  String reportsNoteText(String note);

  /// Below reportsNote.
  ///
  /// In zh, this message translates to:
  /// **'运营者会看到这段附言。服务器上没有留着它，所以没有人能证明是对方写的，运营者也知道这一点。'**
  String get reportsReadNote;

  /// Somebody who gets a report: the operator of the server that the user's account is on.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器的运营者'**
  String get reportsOwnOperator;

  /// Below reportsOwnOperator.
  ///
  /// In zh, this message translates to:
  /// **'{server}。知道是你举报的。'**
  String reportsOwnOperatorText(String server);

  /// Somebody who gets a report: the operator of the server that the reported community is on.
  ///
  /// In zh, this message translates to:
  /// **'社群所在服务器的运营者'**
  String get reportsCommunityOperator;

  /// Somebody who gets a report: the operator of the server that the other account in the private chat is on.
  ///
  /// In zh, this message translates to:
  /// **'对方服务器的运营者'**
  String get reportsPeerOperator;

  /// Below reportsPeerOperator.
  ///
  /// In zh, this message translates to:
  /// **'{server}。看得出是你举报的，因为这段私聊里只有你们两个人。'**
  String reportsPeerOperatorText(String server);

  /// Somebody who gets a report: those who run the public directory of communities.
  ///
  /// In zh, this message translates to:
  /// **'U社 的项目方'**
  String get reportsProject;

  /// Below reportsCommunityOperator: that operator is not told who reported, but sees the members of the community, and with them who has an account on the other server.
  ///
  /// In zh, this message translates to:
  /// **'{server}。只看得到举报来自 {own}。那里没有几个人的话，猜得出是你。'**
  String reportsSeesServer(String server, String own);

  /// Below reportsProject. What the project learns is as in reportsSeesServer.
  ///
  /// In zh, this message translates to:
  /// **'这个社群上架在公开目录里，项目方能把它下架。只看得到举报来自 {own}。那里没有几个人的话，猜得出是你。'**
  String reportsProjectText(String own);

  /// Switch on the page that reports a community: whether the operator of its server gets the report, too.
  ///
  /// In zh, this message translates to:
  /// **'也交给社群所在的服务器'**
  String get reportsForwardCommunity;

  /// Explains reportsForwardCommunity.
  ///
  /// In zh, this message translates to:
  /// **'那里的运营者往往就是群主本人。不想让他们看到，就关掉。'**
  String get reportsForwardCommunityText;

  /// After reportsForwardCommunityText, when the community is in the public directory.
  ///
  /// In zh, this message translates to:
  /// **'关掉以后，项目方照样会收到。'**
  String get reportsForwardListed;

  /// Switch on the page that reports a private chat: whether the operator of the other account's server gets the report, too.
  ///
  /// In zh, this message translates to:
  /// **'也交给对方的服务器'**
  String get reportsForwardPeer;

  /// Explains reportsForwardPeer.
  ///
  /// In zh, this message translates to:
  /// **'只有那里的运营者能暂停对方的账号。不想让他们看到，就关掉。'**
  String get reportsForwardPeerText;

  /// Below the field for what the user adds to a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'运营者会看到原文。别写名字、号码和邮箱。'**
  String get reportsAdvice;

  /// Error on the page that sends a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器不接受这份举报：它找不到你要举报的社群或者私聊。'**
  String get reportsTargetInvalid;

  /// Error after the user sent a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'有一条消息和服务器上的对不上，或者这台手机没有它的密钥，所以举报没有提交。去掉那一条再试。'**
  String get reportsMessageDiffers;

  /// Button below reportsMessageDiffers: goes to the message.
  ///
  /// In zh, this message translates to:
  /// **'看是哪一条'**
  String get reportsWhichOne;

  /// Button below reportsMessageDiffers: the message no longer goes with the report.
  ///
  /// In zh, this message translates to:
  /// **'去掉它'**
  String get reportsTakeOut;

  /// Error after the user sent a report about a request for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'找不到这个请求或者里面的附言了，可能刚刚撤回。可以不附上附言再试一次。'**
  String get reportsRequestGone;

  /// Error after the user sent a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'你选的消息有一条已经找不到了。换几条再试。'**
  String get reportsMessageGone;

  /// Error after the user sent a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'一份举报最多附 20 条消息。去掉几条再试。'**
  String get reportsTooManyMessages;

  /// Error after the user sent a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'你今天举报了太多次。明天再试。'**
  String get reportsTooManyToday;

  /// Error on the page that sends a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'你的账号被服务器的运营者暂停了，现在不能举报。'**
  String get reportsSuspended;

  /// Error after the user sent a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'服务器没有回答，不知道举报交上去了没有。再提交一次也没有关系。'**
  String get reportsNobodyKnows;

  /// Below the messages on the page of reportsChooseMessages, before the user has picked any.
  ///
  /// In zh, this message translates to:
  /// **'点一条消息就选上，最多 20 条。自己发的不能选。'**
  String get reportsChooseHint;

  /// Below the messages on the page of reportsChooseMessages.
  ///
  /// In zh, this message translates to:
  /// **'选了 {count} 条，最多 20 条'**
  String reportsChosenOf(int count);

  /// Shown for a moment when the user picks one more message than a report can have.
  ///
  /// In zh, this message translates to:
  /// **'最多选 20 条'**
  String get reportsChosenMost;

  /// On the page of reportsChooseMessages.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上没有这个社群的消息'**
  String get reportsNothingToChoose;

  /// Heading of the page after the user sent a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'举报已经提交'**
  String get reportsSubmitted;

  /// Below reportsSubmitted. “我的” is the name of a tab, and the page a row on it: reportsOperators.
  ///
  /// In zh, this message translates to:
  /// **'处理了没有、有没有采取措施，以后在“我的”的“{page}”里看。'**
  String reportsSubmittedText(String page);

  /// Name of the row with the number of a report to the operators. A tap copies it.
  ///
  /// In zh, this message translates to:
  /// **'举报编号'**
  String get reportsNumber;

  /// Below reportsNumber.
  ///
  /// In zh, this message translates to:
  /// **'要问运营者的话，告诉他们这个编号。'**
  String get reportsNumberText;

  /// Title above those who got a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'已经交给'**
  String get reportsWentTo;

  /// Title above what the server found of the messages in a report.
  ///
  /// In zh, this message translates to:
  /// **'附上的消息'**
  String get reportsIncluded;

  /// On the page after a report: how many messages match what the server has.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条核对过了'**
  String reportsVerified(int count);

  /// Below reportsVerified.
  ///
  /// In zh, this message translates to:
  /// **'和服务器上的一样，运营者看得到内容。'**
  String get reportsVerifiedText;

  /// On the page after a report: how many messages only the phone of the reporter has: they went from phone to phone, the server has deleted them by now, or the phone does not have their keys any more.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条没有办法核对'**
  String reportsUnverified(int count);

  /// Below reportsUnverified.
  ///
  /// In zh, this message translates to:
  /// **'只有你的手机上有。运营者看得到文字，图片、语音和文件只看得到文件名，也知道没有人能证明。'**
  String get reportsUnverifiedText;

  /// On the page after a report: how many messages did not match, or were taken back.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条没有通过核对'**
  String reportsFailed(int count);

  /// Below reportsFailed.
  ///
  /// In zh, this message translates to:
  /// **'可能已经撤回了。运营者只知道你指的是哪条，看不到内容。'**
  String get reportsFailedText;

  /// On the page after a report: how many messages the server does not have any more.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条在服务器上已经没有了'**
  String reportsNotHeld(int count);

  /// Below reportsNotHeld.
  ///
  /// In zh, this message translates to:
  /// **'运营者只知道你指的是哪条，看不到内容。'**
  String get reportsNotHeldText;

  /// On the page after the user reported a private chat, above a button that blocks the other person.
  ///
  /// In zh, this message translates to:
  /// **'举报不会让对方停下来'**
  String get reportsStillThere;

  /// Below reportsStillThere.
  ///
  /// In zh, this message translates to:
  /// **'不想再收到对方的消息，就拉黑对方。'**
  String get reportsStillThereText;

  /// Row on the Me tab and title of the page that it opens: the reports that the user sent to the operators of servers, and what came of them.
  ///
  /// In zh, this message translates to:
  /// **'交给运营者的举报'**
  String get reportsOperators;

  /// Below reportsMineNone on the page of reportsOperators.
  ///
  /// In zh, this message translates to:
  /// **'你向运营者举报以后，会列在这里，处理了没有也写在这里。'**
  String get reportsOperatorsNoneText;

  /// Below the reports on the page of reportsOperators.
  ///
  /// In zh, this message translates to:
  /// **'处理完再过一段时间，服务器就不再记得是谁举报的，这里也不再列出来。'**
  String get reportsOperatorsForgets;

  /// On the page of reportsOperators when the user's server has an old version.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器还说不出处理的结果'**
  String get reportsOperatorsTooOld;

  /// Below reportsOperatorsTooOld.
  ///
  /// In zh, this message translates to:
  /// **'它的版本太旧。想知道结果，就把举报编号告诉它的运营者。'**
  String get reportsOperatorsTooOldText;

  /// What a report to the operators is about, in a list of them.
  ///
  /// In zh, this message translates to:
  /// **'和“{name}”的私聊'**
  String reportsChatWith(String name);

  /// What a report to the operators is about when the phone does not have the chat any more.
  ///
  /// In zh, this message translates to:
  /// **'一段私聊'**
  String get reportsChatUnknown;

  /// What a report to the operators is about, in a list of them.
  ///
  /// In zh, this message translates to:
  /// **'社群“{name}”'**
  String reportsCommunityNamed(String name);

  /// What a report to the operators is about when the phone does not know the community.
  ///
  /// In zh, this message translates to:
  /// **'{server} 上的社群'**
  String reportsCommunityOn(String server);

  /// Below reportsChatUnknown.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上已经没有了'**
  String get reportsNotHere;

  /// What came of a report to the operators: nothing so far.
  ///
  /// In zh, this message translates to:
  /// **'还没有处理'**
  String get reportsUndecided;

  /// Explains reportsUndecided.
  ///
  /// In zh, this message translates to:
  /// **'{server} 的运营者还没有处理这份举报。处理了以后，这里会写明。'**
  String reportsUndecidedText(String server);

  /// What came of a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'采取了措施'**
  String get reportsActed;

  /// Explains reportsActed.
  ///
  /// In zh, this message translates to:
  /// **'{server} 的运营者在 {time} 处理了这份举报。具体做了什么涉及别人，所以这里不写。'**
  String reportsActedText(String server, String time);

  /// What came of a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'没有发现问题'**
  String get reportsNothingWrong;

  /// Explains reportsNothingWrong.
  ///
  /// In zh, this message translates to:
  /// **'{server} 的运营者在 {time} 看过这份举报，没有发现违反规则的地方。'**
  String reportsNothingWrongText(String server, String time);

  /// What came of a report to the operators, when this version of the app does not know the outcome that the server says.
  ///
  /// In zh, this message translates to:
  /// **'处理过了'**
  String get reportsLookedAt;

  /// Explains reportsLookedAt.
  ///
  /// In zh, this message translates to:
  /// **'{server} 的运营者在 {time} 处理了这份举报。这个版本的 App 认不出结果，更新以后再看。'**
  String reportsLookedAtText(String server, String time);

  /// Title of the notice about what the user can do about the outcome of a report to the operators.
  ///
  /// In zh, this message translates to:
  /// **'不满意这个结果？'**
  String get reportsDisagree;

  /// Below reportsDisagree, for accounts on any other server than the official one.
  ///
  /// In zh, this message translates to:
  /// **'把举报编号告诉 {server} 的运营者，请他们再看一次。那台服务器不是我们运营的。'**
  String reportsDisagreeOwn(String server);

  /// Below reportsDisagree, for accounts on the official server. The button reportsDisagreeHow follows.
  ///
  /// In zh, this message translates to:
  /// **'写信告诉我们，附上举报编号，我们再看一次。地址在官网上。'**
  String get reportsDisagreeOfficial;

  /// Button below reportsDisagreeOfficial that opens the page of the website.
  ///
  /// In zh, this message translates to:
  /// **'看申诉的办法'**
  String get reportsDisagreeHow;

  /// Below those who got a report to the operators, on the page about what came of it.
  ///
  /// In zh, this message translates to:
  /// **'上面写的只是你的服务器怎样处理。别的运营者各自处理，结果不会告诉你。'**
  String get reportsOthersDecide;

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

  /// Title of a notice on the page about a report that the user sent to the owner and the admins of a community, when its reason is reportsMinors. Below it stands reportsMinorsOperatorsText and a button with reportsCommunityRow.
  ///
  /// In zh, this message translates to:
  /// **'也可以告诉运营者'**
  String get reportsMinorsOperators;

  /// Explains reportsMinorsOperators.
  ///
  /// In zh, this message translates to:
  /// **'这份举报只交给群主和管理员。伤害未成年人的事，服务器的运营者也该知道：他们能关闭社群，也能暂停账号。'**
  String get reportsMinorsOperatorsText;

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
  /// **'对方的加密身份和这台手机记着的不一样。可能是换了手机，或者重新设置了加密，也可能有人在冒充。先想办法问清楚，你确认以后才会交给对方。'**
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

  /// On a page about what the operator of a server did to a community or a message of the user, until the server has answered.
  ///
  /// In zh, this message translates to:
  /// **'正在问服务器为什么'**
  String get reportsWhyAsking;

  /// On that page, the title of the rule that was broken, such as reportsScam.
  ///
  /// In zh, this message translates to:
  /// **'理由'**
  String get reportsWhyReason;

  /// Below reportsWhyReason when the operator gave no reason and wrote nothing.
  ///
  /// In zh, this message translates to:
  /// **'运营者没有写明，可以去问。'**
  String get reportsWhyNone;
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
