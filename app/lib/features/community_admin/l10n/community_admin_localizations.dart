// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'community_admin_localizations_en.dart';
import 'community_admin_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of CommunityAdminLocalizations
/// returned by `CommunityAdminLocalizations.of(context)`.
///
/// Applications need to include `CommunityAdminLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/community_admin_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: CommunityAdminLocalizations.localizationsDelegates,
///   supportedLocales: CommunityAdminLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the CommunityAdminLocalizations.supportedLocales
/// property.
abstract class CommunityAdminLocalizations {
  CommunityAdminLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static CommunityAdminLocalizations of(BuildContext context) {
    return Localizations.of<CommunityAdminLocalizations>(
      context,
      CommunityAdminLocalizations,
    )!;
  }

  static const LocalizationsDelegate<CommunityAdminLocalizations> delegate =
      _CommunityAdminLocalizationsDelegate();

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

  /// Title of the page on which the owner and the admins manage a community, and of the row that opens it.
  ///
  /// In zh, this message translates to:
  /// **'管理社群'**
  String get adminManage;

  /// What screen readers say for the number on the row adminManage: applications to review and invitations to complete.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, other{{count} 件事等你处理}}'**
  String adminToDo(int count);

  /// Title of the page with the applications to join a community, and of the row that opens it.
  ///
  /// In zh, this message translates to:
  /// **'入群申请'**
  String get adminApplications;

  /// Shown instead of the list of applications when it is empty.
  ///
  /// In zh, this message translates to:
  /// **'没有等着审核的申请'**
  String get adminApplicationsNone;

  /// Below adminApplicationsNone.
  ///
  /// In zh, this message translates to:
  /// **'有人申请加入的时候，“消息”页会提醒你。'**
  String get adminApplicationsNoneText;

  /// Shown instead of the list of applications when the user may not review any.
  ///
  /// In zh, this message translates to:
  /// **'现在不能审核申请'**
  String get adminApplicationsOff;

  /// Below adminApplicationsOff.
  ///
  /// In zh, this message translates to:
  /// **'只有加入方式是“申请后审核”的社群才有申请，由群主和管理员审核。'**
  String get adminApplicationsOffText;

  /// At the top of the list of applications: what an approval gives away.
  ///
  /// In zh, this message translates to:
  /// **'你同意以后，这部手机会把群公告、群文件和还没到期的聊天消息交给对方，对方看得到加入之前的内容。'**
  String get adminApproveGives;

  /// The same as adminApproveGives where the owner turned earlier chat messages off for new members.
  ///
  /// In zh, this message translates to:
  /// **'你同意以后，这部手机会把以前的群公告和群文件交给对方。加入之前的聊天消息，对方看不到。'**
  String get adminApproveGivesLess;

  /// Below adminApproveGives and similar texts.
  ///
  /// In zh, this message translates to:
  /// **'邀请要一个频道一个频道地发，有时要几分钟。你不用等在这一页，它会接着发。'**
  String get adminTakesTime;

  /// Heading of an applicant's answer to the question of the community.
  ///
  /// In zh, this message translates to:
  /// **'回答'**
  String get adminAnswer;

  /// Shown instead of the answer of an applicant who gave none.
  ///
  /// In zh, this message translates to:
  /// **'没有回答'**
  String get adminNoAnswer;

  /// Button: lets an applicant in.
  ///
  /// In zh, this message translates to:
  /// **'同意'**
  String get adminApprove;

  /// Button: turns an application down.
  ///
  /// In zh, this message translates to:
  /// **'拒绝'**
  String get adminReject;

  /// On an application after the user approved it and everything was sent.
  ///
  /// In zh, this message translates to:
  /// **'已同意，邀请都发出去了。'**
  String get adminApproved;

  /// On an application after the user turned it down.
  ///
  /// In zh, this message translates to:
  /// **'已拒绝。'**
  String get adminRejected;

  /// On an application that went away while the page was open, and when approving or turning down one that is not there any more.
  ///
  /// In zh, this message translates to:
  /// **'这份申请已经不在了。对方撤回了，或者别的管理员处理过了。'**
  String get adminApplicationGone;

  /// Heading of the page on which the user turns an application down.
  ///
  /// In zh, this message translates to:
  /// **'拒绝“{name}”的申请'**
  String adminRejectHeading(String name);

  /// Below adminRejectHeading.
  ///
  /// In zh, this message translates to:
  /// **'对方会知道没有通过。没有拉黑的话，以后还可以再申请。'**
  String get adminRejectText;

  /// Label of the field for why the user turns down or takes out somebody.
  ///
  /// In zh, this message translates to:
  /// **'理由（可以不写）'**
  String get adminReason;

  /// Below the field adminReason.
  ///
  /// In zh, this message translates to:
  /// **'对方看得到。理由不加密，经手的服务器也看得到。'**
  String get adminReasonSeen;

  /// While the invitations of somebody have not started to go out.
  ///
  /// In zh, this message translates to:
  /// **'正在准备邀请'**
  String get adminPreparing;

  /// While the invitations of somebody wait for those of others.
  ///
  /// In zh, this message translates to:
  /// **'在排队，前面还有别人的邀请没发完'**
  String get adminInLine;

  /// While the first invitation of somebody goes out.
  ///
  /// In zh, this message translates to:
  /// **'正在邀请进社群'**
  String get adminSendingSpace;

  /// While the invitations of somebody into the channels go out.
  ///
  /// In zh, this message translates to:
  /// **'正在发各个频道的邀请'**
  String get adminSendingChannels;

  /// While the invitations of somebody are held up by a rate limit.
  ///
  /// In zh, this message translates to:
  /// **'服务器要求等一会儿，到时候会接着发'**
  String get adminSendingWait;

  /// How many of the invitations of somebody are out.
  ///
  /// In zh, this message translates to:
  /// **'{done} / {total}'**
  String adminSendingCount(int done, int total);

  /// Button: stops the invitations that are going out.
  ///
  /// In zh, this message translates to:
  /// **'停止'**
  String get adminStop;

  /// After the user stopped the invitations of somebody half way.
  ///
  /// In zh, this message translates to:
  /// **'停下来了。社群的邀请已经发出去，有的频道还没有。'**
  String get adminStopped;

  /// Title of why the invitations of somebody stopped half way.
  ///
  /// In zh, this message translates to:
  /// **'社群的邀请发出去了，有的频道还没有'**
  String get adminPartly;

  /// Below adminPartly and on those whom this phone is still inviting.
  ///
  /// In zh, this message translates to:
  /// **'这部手机过一会儿会接着发，不用你做什么。'**
  String get adminPartlyGoesOn;

  /// Button: sends the invitations that are still missing.
  ///
  /// In zh, this message translates to:
  /// **'接着发'**
  String get adminGoOn;

  /// Why somebody is not invited: this phone knows another encryption identity of theirs.
  ///
  /// In zh, this message translates to:
  /// **'可能是对方换了手机，或者重新设置了加密，也可能有人在冒充。先当面或者打电话问一问。你确认之前，社群的内容不会交给对方。'**
  String get adminIdentityChangedText;

  /// Why somebody is not invited: this phone lost whom the private chat was with.
  ///
  /// In zh, this message translates to:
  /// **'你和对方私聊过，可是这部手机不记得对方当时的身份，比如聊天是从服务器恢复的。先当面或者打电话问一问。你确认之前，社群的内容不会交给对方。'**
  String get adminIdentityLostText;

  /// Why somebody is not invited: they have no encryption identity yet.
  ///
  /// In zh, this message translates to:
  /// **'对方登录 U社 以后，App 会自己设好。到时候再试一次。'**
  String get adminIdentityNotSetUpText;

  /// Why somebody is not invited: they are changing their key right now.
  ///
  /// In zh, this message translates to:
  /// **'一般几秒钟就好。过一分钟再试一次。'**
  String get adminIdentityUpdatingText;

  /// Why somebody is not invited: their identity failed its check.
  ///
  /// In zh, this message translates to:
  /// **'服务器给出的身份证明不对，有人可能在冒充对方。请当面扫对方手机上的二维码核对。核对之前，社群的内容不会交给对方。'**
  String get adminIdentityRefusedText;

  /// Asks the user before they confirm somebody's changed encryption identity in order to invite them.
  ///
  /// In zh, this message translates to:
  /// **'确认以后，社群的内容会交给现在的这个身份。还没有当面或者打电话问过，就先不要确认。'**
  String get adminConfirmText;

  /// Why somebody cannot be invited.
  ///
  /// In zh, this message translates to:
  /// **'对方被这个社群拉黑了，要先解除拉黑。'**
  String get adminErrorBanned;

  /// Why invitations stopped: the server limits how much is handed over in a day.
  ///
  /// In zh, this message translates to:
  /// **'今天能交出去的历史消息到了服务器的上限。'**
  String get adminErrorBudget;

  /// Why invitations stopped.
  ///
  /// In zh, this message translates to:
  /// **'对方已经不在这个社群里了。'**
  String get adminErrorLeft;

  /// Why somebody cannot be invited.
  ///
  /// In zh, this message translates to:
  /// **'找不到这个账号。'**
  String get adminErrorNobody;

  /// Title of the page on which the user scans the code of whom to invite, and of the row that opens it.
  ///
  /// In zh, this message translates to:
  /// **'邀请成员'**
  String get adminInvite;

  /// Below adminInvite on the row.
  ///
  /// In zh, this message translates to:
  /// **'扫对方的二维码，或者粘贴对方的链接'**
  String get adminInviteRowText;

  /// Below the picture of the camera on the page adminInvite.
  ///
  /// In zh, this message translates to:
  /// **'请对方打开“我的”里的“我的二维码”给你扫，也可以让对方把链接发给你。'**
  String get adminInviteHint;

  /// Title of a dialog: the code or the link leads somewhere else.
  ///
  /// In zh, this message translates to:
  /// **'{from, select, code{这不是账号的二维码} other{这不是账号的链接}}'**
  String adminInviteOther(String from);

  /// Below adminInviteOther.
  ///
  /// In zh, this message translates to:
  /// **'邀请谁，就用谁自己的二维码或链接，在对方手机的“我的”里。'**
  String get adminInviteOtherText;

  /// Shown instead of the page adminInvite when the user may not do it any more.
  ///
  /// In zh, this message translates to:
  /// **'现在不能邀请成员'**
  String get adminInviteOff;

  /// Below adminInviteOff.
  ///
  /// In zh, this message translates to:
  /// **'只有群主和管理员能邀请。'**
  String get adminInviteOffText;

  /// On the page about whom to invite, or why somebody cannot be invited.
  ///
  /// In zh, this message translates to:
  /// **'对方已经在这个社群里了。'**
  String get adminIsMember;

  /// On the page about whom to invite.
  ///
  /// In zh, this message translates to:
  /// **'已经邀请过，对方还没有接受。上次要是没有发完，可以再发一次，只补还没有发的。'**
  String get adminIsInvited;

  /// Above the button adminInviteSend: what the invitation gives away.
  ///
  /// In zh, this message translates to:
  /// **'邀请以后，这部手机会把群公告、群文件和还没到期的聊天消息交给对方。对方接受了，就看得到加入之前的内容。'**
  String get adminInviteGives;

  /// The same as adminInviteGives where the owner turned earlier chat messages off for new members.
  ///
  /// In zh, this message translates to:
  /// **'邀请以后，这部手机会把以前的群公告和群文件交给对方。加入之前的聊天消息，对方看不到。'**
  String get adminInviteGivesLess;

  /// Above the button adminInviteSend in a community that is open to everybody.
  ///
  /// In zh, this message translates to:
  /// **'谁都能加入这个社群。对方会收到邀请，接受了就进来。'**
  String get adminInviteOpen;

  /// Button: invites the person on the page.
  ///
  /// In zh, this message translates to:
  /// **'邀请进社群'**
  String get adminInviteSend;

  /// Button: invites somebody again who has not accepted yet.
  ///
  /// In zh, this message translates to:
  /// **'再发一次邀请'**
  String get adminInviteAgain;

  /// After the invitations of somebody went out.
  ///
  /// In zh, this message translates to:
  /// **'邀请发出去了，等对方接受。'**
  String get adminInviteSent;

  /// Button after an invitation went out: back to the scanner.
  ///
  /// In zh, this message translates to:
  /// **'再邀请一位'**
  String get adminInviteNext;

  /// Title of the page with the members who have not been invited into every channel, and of the row that opens it.
  ///
  /// In zh, this message translates to:
  /// **'没有发完的邀请'**
  String get adminWaiting;

  /// On the row adminWaiting: how many wait.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, other{{count} 名成员}}'**
  String adminWaitingCount(int count);

  /// Shown instead of the list of unfinished invitations when it is empty.
  ///
  /// In zh, this message translates to:
  /// **'没有要补发的邀请'**
  String get adminWaitingNone;

  /// At the top of the list of unfinished invitations.
  ///
  /// In zh, this message translates to:
  /// **'这些成员已经在社群里，还没有收到有的频道的邀请，所以看不到里面的内容。同意他们加入的那部手机没有发完，你确认以后，可以由这部手机补发。'**
  String get adminWaitingText;

  /// Below adminWaitingText: why the user has to look at who it is.
  ///
  /// In zh, this message translates to:
  /// **'名单是服务器给的。补发会把以前的内容交给对方，不认识的人先问清楚，不要急着补发。'**
  String get adminWaitingWho;

  /// Heading of the names of the channels that a member has not been invited into.
  ///
  /// In zh, this message translates to:
  /// **'还差的频道'**
  String get adminWaitingChannels;

  /// On a member whom this phone was inviting.
  ///
  /// In zh, this message translates to:
  /// **'对方的加密身份变了，所以这部手机停了下来，等你决定。'**
  String get adminWaitingChanged;

  /// Button: sends a member the invitations that are missing.
  ///
  /// In zh, this message translates to:
  /// **'补发'**
  String get adminWaitingSend;

  /// Asks the user before the missing invitations go out.
  ///
  /// In zh, this message translates to:
  /// **'给“{name}”补发邀请？'**
  String adminWaitingSure(String name);

  /// Below adminWaitingSure.
  ///
  /// In zh, this message translates to:
  /// **'这些频道以前的内容会一起交给对方。先确定对方是你们社群的人。'**
  String get adminWaitingSureText;

  /// On a member after the missing invitations went out.
  ///
  /// In zh, this message translates to:
  /// **'都发出去了。'**
  String get adminWaitingSent;

  /// On a member who went off the list while the page was open.
  ///
  /// In zh, this message translates to:
  /// **'不用补发了。别的手机发完了，或者对方已经退出。'**
  String get adminWaitingGone;

  /// Below the list of unfinished invitations, which names only the first 100.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, other{还有 {count} 名成员也在等，处理完上面的才显示。}}'**
  String adminWaitingMore(int count);

  /// Row on the page adminManage, and title of the page that it opens: how much space the files of each member take.
  ///
  /// In zh, this message translates to:
  /// **'文件空间'**
  String get adminFileUsage;

  /// Explains adminFileUsage in the row.
  ///
  /// In zh, this message translates to:
  /// **'每名成员占用多少，删除群文件'**
  String get adminFileUsageRowText;

  /// Above the members on the page adminFileUsage. The server is that of the user’s own account.
  ///
  /// In zh, this message translates to:
  /// **'只统计账号在 {server} 的成员，占用最多的在最前面。除了群文件，群公告里的文件，还有聊天频道里没有到期的图片、语音和文件，也算在内。点一名成员，可以看这名成员上传的群文件。'**
  String adminFileUsageText(String server);

  /// On the page adminFileUsage when no member has files.
  ///
  /// In zh, this message translates to:
  /// **'还没有成员占用文件空间'**
  String get adminFileUsageNone;

  /// On the page adminFileUsage for somebody who is no longer an admin.
  ///
  /// In zh, this message translates to:
  /// **'现在不能查看文件空间'**
  String get adminFileUsageOff;

  /// Below adminFileUsageOff.
  ///
  /// In zh, this message translates to:
  /// **'只有群主和管理员能查看。'**
  String get adminFileUsageOffText;

  /// Title of the page with the group files that one member uploaded.
  ///
  /// In zh, this message translates to:
  /// **'{name} 的群文件'**
  String adminFilesOf(String name);

  /// On the page adminFilesOf.
  ///
  /// In zh, this message translates to:
  /// **'没有这名成员上传的群文件'**
  String get adminFilesOfNone;

  /// Explains adminFilesOfNone.
  ///
  /// In zh, this message translates to:
  /// **'占用的空间来自群公告里的文件，或者聊天频道里的图片、语音和文件。聊天频道里的到期以后自动清除。'**
  String get adminFilesOfNoneText;

  /// Explains the row on the page adminManage that leads to the members of the community. The role is that of the user.
  ///
  /// In zh, this message translates to:
  /// **'{role, select, owner{任免管理员，禁言，移出和拉黑} other{禁言，移出和拉黑}}'**
  String adminMembersRowText(String role);

  /// Heading of what the owner and the admins can do to a member, on the page about them.
  ///
  /// In zh, this message translates to:
  /// **'管理'**
  String get adminMemberManage;

  /// Row on the page about a member, and the button that confirms it.
  ///
  /// In zh, this message translates to:
  /// **'设为管理员'**
  String get adminMakeAdmin;

  /// Asks the owner before a member becomes an admin.
  ///
  /// In zh, this message translates to:
  /// **'让“{name}”当管理员？'**
  String adminMakeAdminSure(String name);

  /// Below adminMakeAdminSure.
  ///
  /// In zh, this message translates to:
  /// **'管理员能审核申请、邀请成员，能禁言、移出和拉黑成员，能发群公告，也能删除消息和群文件。社群的设置只有你能改。'**
  String get adminMakeAdminText;

  /// Shown for a moment after a member became an admin.
  ///
  /// In zh, this message translates to:
  /// **'“{name}”现在是管理员'**
  String adminMadeAdmin(String name);

  /// Row on the page about an admin, and the button that confirms it.
  ///
  /// In zh, this message translates to:
  /// **'撤销管理员'**
  String get adminRevoke;

  /// Asks the owner before an admin becomes an ordinary member.
  ///
  /// In zh, this message translates to:
  /// **'撤销“{name}”的管理员身份？'**
  String adminRevokeSure(String name);

  /// Below adminRevokeSure.
  ///
  /// In zh, this message translates to:
  /// **'对方还是社群的成员，只是不能再管理。'**
  String get adminRevokeText;

  /// Shown for a moment after an admin became an ordinary member.
  ///
  /// In zh, this message translates to:
  /// **'“{name}”现在是普通成员'**
  String adminRevoked(String name);

  /// Row on the page about a member.
  ///
  /// In zh, this message translates to:
  /// **'移出社群'**
  String get adminRemove;

  /// Explains adminRemove in the row.
  ///
  /// In zh, this message translates to:
  /// **'可以同时拉黑，不让对方再进来'**
  String get adminRemoveRowText;

  /// Heading of the page on which the user removes a member and can give a reason.
  ///
  /// In zh, this message translates to:
  /// **'把“{name}”移出社群'**
  String adminRemoveHeading(String name);

  /// Below adminRemoveHeading.
  ///
  /// In zh, this message translates to:
  /// **'对方不再收到以后的消息和文件，已经收到的还在对方手机上。没有拉黑的话，对方还可以按社群的加入方式再加入。'**
  String get adminRemoveText;

  /// Button: removes the member on the page.
  ///
  /// In zh, this message translates to:
  /// **'移出'**
  String get adminRemoveNow;

  /// Shown for a moment after a member was removed.
  ///
  /// In zh, this message translates to:
  /// **'“{name}”已经移出社群'**
  String adminRemoved(String name);

  /// Next to a tick, on the page on which the user removes a member or turns an application down.
  ///
  /// In zh, this message translates to:
  /// **'同时拉黑'**
  String get adminAlsoBan;

  /// Below adminAlsoBan.
  ///
  /// In zh, this message translates to:
  /// **'解除拉黑之前，对方不能再加入、申请或者被邀请。'**
  String get adminAlsoBanText;

  /// Button in place of adminRemoveNow once adminAlsoBan is ticked.
  ///
  /// In zh, this message translates to:
  /// **'移出并拉黑'**
  String get adminRemoveAndBan;

  /// Button in place of adminReject once adminAlsoBan is ticked.
  ///
  /// In zh, this message translates to:
  /// **'拒绝并拉黑'**
  String get adminRejectAndBan;

  /// Shown for a moment after a member was removed and banned.
  ///
  /// In zh, this message translates to:
  /// **'“{name}”已经移出并拉黑'**
  String adminBanned(String name);

  /// On an application after the user turned it down and banned the applicant.
  ///
  /// In zh, this message translates to:
  /// **'已拒绝，并且拉黑了。'**
  String get adminRejectedAndBanned;

  /// Row on the page about somebody who has not accepted yet, and the button that confirms it.
  ///
  /// In zh, this message translates to:
  /// **'收回邀请'**
  String get adminTakeBack;

  /// Asks the user before an invitation is taken back.
  ///
  /// In zh, this message translates to:
  /// **'收回给“{name}”的邀请？'**
  String adminTakeBackSure(String name);

  /// Below adminTakeBackSure.
  ///
  /// In zh, this message translates to:
  /// **'对方不能再用这次邀请加入。以后可以重新邀请。'**
  String get adminTakeBackText;

  /// Shown for a moment after an invitation was taken back.
  ///
  /// In zh, this message translates to:
  /// **'邀请已经收回'**
  String get adminTakenBack;

  /// Row on the page about a member: opens the choice for how long. Also the title of the page about muting, and the row that opens it.
  ///
  /// In zh, this message translates to:
  /// **'禁言'**
  String get adminMute;

  /// Explains adminMute in the row on the page adminManage.
  ///
  /// In zh, this message translates to:
  /// **'全员禁言，看谁被禁言了'**
  String get adminMuteRowText;

  /// Above the choices of 10 minutes to 30 days.
  ///
  /// In zh, this message translates to:
  /// **'禁言“{name}”多久？到时间以前，对方不能在任何频道发言，也不能上传群文件。'**
  String adminMuteHowLong(String name);

  /// Row on the page about a member who is muted: opens the choice for how long, from now on.
  ///
  /// In zh, this message translates to:
  /// **'改禁言的时间'**
  String get adminMuteAgain;

  /// Row on the page about a member who is muted.
  ///
  /// In zh, this message translates to:
  /// **'解除禁言'**
  String get adminUnmute;

  /// Shown for a moment after a member was unmuted.
  ///
  /// In zh, this message translates to:
  /// **'已经解除禁言'**
  String get adminUnmuted;

  /// A switch on the page adminMute.
  ///
  /// In zh, this message translates to:
  /// **'全员禁言'**
  String get adminMuteAll;

  /// Explains adminMuteAll.
  ///
  /// In zh, this message translates to:
  /// **'只有群主和管理员能发言和上传群文件。'**
  String get adminMuteAllText;

  /// On the row adminMute while everyone is muted.
  ///
  /// In zh, this message translates to:
  /// **'全员禁言中'**
  String get adminMuteAllOn;

  /// Heading of the members who are muted, on the page adminMute.
  ///
  /// In zh, this message translates to:
  /// **'被禁言的成员（{count}）'**
  String adminMutedCount(int count);

  /// On the page adminMute when nobody is muted by name.
  ///
  /// In zh, this message translates to:
  /// **'没有单独被禁言的成员。要禁言一个人，在成员列表里点开对方。'**
  String get adminMutedNone;

  /// Title of the page with the accounts that are banned from the community, and the row that opens it.
  ///
  /// In zh, this message translates to:
  /// **'拉黑名单'**
  String get adminBans;

  /// Explains adminBans in the row.
  ///
  /// In zh, this message translates to:
  /// **'不能再加入这个社群的账号'**
  String get adminBansRowText;

  /// Shown instead of the list of banned accounts when it is empty.
  ///
  /// In zh, this message translates to:
  /// **'没有拉黑任何账号'**
  String get adminBansNone;

  /// Above the list of banned accounts.
  ///
  /// In zh, this message translates to:
  /// **'解除拉黑以后，对方不会自动回来，要按社群的加入方式再加入。'**
  String get adminBansText;

  /// Heading of the reason that was given for a ban.
  ///
  /// In zh, this message translates to:
  /// **'理由'**
  String get adminBanReason;

  /// Heading of who banned the account: an admin’s name or account, or the operator of the server.
  ///
  /// In zh, this message translates to:
  /// **'谁拉黑的'**
  String get adminBannedBy;

  /// Button on a banned account.
  ///
  /// In zh, this message translates to:
  /// **'解除拉黑'**
  String get adminUnban;

  /// On an account after the user lifted the ban.
  ///
  /// In zh, this message translates to:
  /// **'已经解除拉黑。'**
  String get adminUnbanned;

  /// On an account that went off the list while the page was open.
  ///
  /// In zh, this message translates to:
  /// **'已经不在名单里了，可能是别的管理员解除的。'**
  String get adminUnbannedElsewhere;

  /// Below something that the owner or an admin has just changed, when there was no answer within 20 seconds.
  ///
  /// In zh, this message translates to:
  /// **'改动已经发给社群所在的服务器，它还没有确认，所以现在还没有生效。确认以后这里会自己更新，不用等在这一页。'**
  String get adminUnconfirmed;

  /// Title of a notice: the server rejected a change after the app had stopped waiting for it.
  ///
  /// In zh, this message translates to:
  /// **'{part, select, settings{社群的设置没有改成} admins{管理员的任免没有生效} channels{频道的改动没有生效} mute{有一项禁言的改动没有生效} muteAll{全员禁言的改动没有生效} listing{目录里的资料没有改成} joinQuestion{入群问题没有改成} other{社群没有解散}}'**
  String adminNotChanged(String part);

  /// Below adminNotChanged: the reason that the server gave.
  ///
  /// In zh, this message translates to:
  /// **'{reason, select, insufficientPower{服务器处理的时候，你已经没有这个权限了。} invalidMuteTarget{对方是群主或管理员，不能禁言。} limitExceeded{超过了服务器的上限。} unsupportedChange{服务器不允许这样改。} invalidFormat{服务器认不出这项改动，可能要更新 App。} other{服务器没有说明原因。}}'**
  String adminNotChangedWhy(String reason);

  /// Error below something that the owner wanted to change.
  ///
  /// In zh, this message translates to:
  /// **'服务器不允许这样改。'**
  String get adminErrorUnsupported;

  /// Error after muting somebody.
  ///
  /// In zh, this message translates to:
  /// **'对方现在是群主或管理员，不能禁言。'**
  String get adminErrorMuteTarget;

  /// Error below something that the owner or an admin wanted to change.
  ///
  /// In zh, this message translates to:
  /// **'服务器没有接受这项改动。'**
  String get adminErrorRefused;

  /// Error after muting somebody.
  ///
  /// In zh, this message translates to:
  /// **'同时被禁言的人已经有 {max} 个，到了上限。先解除几个，或者用全员禁言。'**
  String adminLimitMuted(int max);

  /// On a page for managing a community, for somebody who is no longer the owner or an admin.
  ///
  /// In zh, this message translates to:
  /// **'你现在不能管理这个社群'**
  String get adminOff;

  /// Below adminOff.
  ///
  /// In zh, this message translates to:
  /// **'只有群主和管理员能管理。你的身份可能刚刚变了。'**
  String get adminOffText;
}

class _CommunityAdminLocalizationsDelegate
    extends LocalizationsDelegate<CommunityAdminLocalizations> {
  const _CommunityAdminLocalizationsDelegate();

  @override
  Future<CommunityAdminLocalizations> load(Locale locale) {
    return SynchronousFuture<CommunityAdminLocalizations>(
      lookupCommunityAdminLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_CommunityAdminLocalizationsDelegate old) => false;
}

CommunityAdminLocalizations lookupCommunityAdminLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return CommunityAdminLocalizationsEn();
    case 'zh':
      return CommunityAdminLocalizationsZh();
  }

  throw FlutterError(
    'CommunityAdminLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
