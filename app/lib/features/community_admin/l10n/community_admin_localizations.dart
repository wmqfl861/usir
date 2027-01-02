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
  /// **'你同意以后，这台手机会把群公告、群文件和还没到期的聊天消息交给对方，对方看得到加入之前的内容。'**
  String get adminApproveGives;

  /// The same as adminApproveGives where the owner turned earlier chat messages off for new members.
  ///
  /// In zh, this message translates to:
  /// **'你同意以后，这台手机会把以前的群公告和群文件交给对方。加入之前的聊天消息，对方看不到。'**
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
  /// **'对方看得到。理由不加密，社群里别的人和经手的服务器也可能看到。'**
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
  /// **'这台手机过一会儿会接着发，不用你做什么。'**
  String get adminPartlyGoesOn;

  /// Button: sends the invitations that are still missing.
  ///
  /// In zh, this message translates to:
  /// **'接着发'**
  String get adminGoOn;

  /// Title above adminIdentityChangedText.
  ///
  /// In zh, this message translates to:
  /// **'对方的加密身份对不上'**
  String get adminIdentityChanged;

  /// Why somebody is not invited: this phone knows another encryption identity of theirs, or the user scanned another one on their phone.
  ///
  /// In zh, this message translates to:
  /// **'服务器给出的身份，和这台手机记着的不是同一个。可能是对方换了手机，或者重新设置了加密，也可能有人在冒充。先当面或者打电话问一问。你确认之前，社群的内容不会交给对方。'**
  String get adminIdentityChangedText;

  /// Why somebody is not invited: this phone lost whom the private chat was with.
  ///
  /// In zh, this message translates to:
  /// **'你和对方私聊过，可是这台手机不记得对方当时的身份，比如聊天是从服务器恢复的。先当面或者打电话问一问。你确认之前，社群的内容不会交给对方。'**
  String get adminIdentityLostText;

  /// Why somebody is not invited: they have no encryption identity yet.
  ///
  /// In zh, this message translates to:
  /// **'对方登录 U社 以后，App 会自己设好。到时候再试一次。'**
  String get adminIdentityNotSetUpText;

  /// Why somebody is not invited: they are changing their key right now.
  ///
  /// In zh, this message translates to:
  /// **'一般几秒钟就好，过一会儿再试一次。'**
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

  /// Why somebody cannot be invited: the operator of the user's server has blocked their server, or the two are not connected.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器不和这个账号的服务器来往，邀请不了。'**
  String get adminErrorServerBlocked;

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
  /// **'邀请以后，这台手机会把群公告、群文件和还没到期的聊天消息交给对方。对方接受了，就看得到加入之前的内容。'**
  String get adminInviteGives;

  /// The same as adminInviteGives where the owner turned earlier chat messages off for new members.
  ///
  /// In zh, this message translates to:
  /// **'邀请以后，这台手机会把以前的群公告和群文件交给对方。加入之前的聊天消息，对方看不到。'**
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
  /// **'这些成员已经在社群里，还没有收到有的频道的邀请，所以看不到里面的内容。同意他们加入的那台手机没有发完，你确认以后，可以由这台手机补发。'**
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
  /// **'对方的加密身份对不上，所以这台手机停了下来，等你决定。'**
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

  /// Heading of the settings on the page adminManage. Only the owner sees them.
  ///
  /// In zh, this message translates to:
  /// **'社群设置'**
  String get adminSettings;

  /// Shown for a moment after a setting of the community was saved.
  ///
  /// In zh, this message translates to:
  /// **'已保存'**
  String get adminSaved;

  /// Row on the page adminManage, and title of the page that it opens.
  ///
  /// In zh, this message translates to:
  /// **'头像、名称和简介'**
  String get adminProfile;

  /// On the page adminProfile.
  ///
  /// In zh, this message translates to:
  /// **'头像、名称和简介都不加密。有社群链接的人看得到头像和名称，上架以后，别人在社群目录里都看得到。'**
  String get adminProfileText;

  /// Shown for a moment once the community has another picture.
  ///
  /// In zh, this message translates to:
  /// **'头像换好了'**
  String get adminPictureChanged;

  /// Shown for a moment once the community has no picture any more.
  ///
  /// In zh, this message translates to:
  /// **'头像去掉了'**
  String get adminPictureRemoved;

  /// Below the three ways to join, in a community that anyone can join.
  ///
  /// In zh, this message translates to:
  /// **'改成后两种，就会开始端到端加密，以后不能再改回自由加入。'**
  String get adminModeOneWay;

  /// Below the two ways to join that are left in an encrypted community.
  ///
  /// In zh, this message translates to:
  /// **'社群已经端到端加密，不能再改成自由加入。'**
  String get adminModeStays;

  /// Asks the owner before a change that has consequences.
  ///
  /// In zh, this message translates to:
  /// **'加入方式改成“{mode}”？'**
  String adminModeSure(String mode);

  /// Below adminModeSure: what comes of the change.
  ///
  /// In zh, this message translates to:
  /// **'每个频道都会开始端到端加密，以后关不掉。以前的消息没有加密，服务器仍然看得到。'**
  String get adminModeEncrypts;

  /// Below adminModeSure: what comes of the change.
  ///
  /// In zh, this message translates to:
  /// **'社群同时从社群目录里下架，别人搜不到了。'**
  String get adminModeUnlists;

  /// Below adminModeSure: what comes of the change.
  ///
  /// In zh, this message translates to:
  /// **'还有 {count} 份申请没有审核，改了以后就不能审核了。想让谁进来，先去审核。'**
  String adminModeApplications(int count);

  /// Button: goes through with the change that adminModeSure is about.
  ///
  /// In zh, this message translates to:
  /// **'更改'**
  String get adminModeChange;

  /// Row on the page adminManage, and title of the page that it opens.
  ///
  /// In zh, this message translates to:
  /// **'入群问题'**
  String get adminQuestion;

  /// On the row adminQuestion while there is no question.
  ///
  /// In zh, this message translates to:
  /// **'没有设置'**
  String get adminQuestionNone;

  /// On the page adminQuestion.
  ///
  /// In zh, this message translates to:
  /// **'申请加入的人会看到这个问题，回答随申请一起送来，审核的时候看得到。问题和回答都不加密，社群里别的人也可能看到。申请处理完或者撤回以后，回答就删掉。'**
  String get adminQuestionText;

  /// Label of the field on the page adminQuestion.
  ///
  /// In zh, this message translates to:
  /// **'问题（不写就不问）'**
  String get adminQuestionField;

  /// Title of the page where the owner chooses how long the server keeps the chat messages.
  ///
  /// In zh, this message translates to:
  /// **'聊天消息保留多久'**
  String get adminRetention;

  /// Above the choice how long chat messages are kept.
  ///
  /// In zh, this message translates to:
  /// **'到期的聊天消息从服务器上删掉，里面的图片、语音和文件也一样。成员手机上已经收到的还在。群公告和群文件一直留到群主删除。'**
  String get adminRetentionText;

  /// Asks the owner before chat messages are kept for a shorter time.
  ///
  /// In zh, this message translates to:
  /// **'聊天消息只保留 {days, plural, other{{days} 天}}？'**
  String adminRetentionSure(int days);

  /// Below adminRetentionSure.
  ///
  /// In zh, this message translates to:
  /// **'比这更早的聊天消息很快就从服务器上删掉，以后改长了也找不回来。'**
  String get adminRetentionSureText;

  /// Button: goes through with what adminRetentionSure is about.
  ///
  /// In zh, this message translates to:
  /// **'改短'**
  String get adminRetentionShorter;

  /// Below the choice how long chat messages are kept, while the app does not know what the server allows.
  ///
  /// In zh, this message translates to:
  /// **'还不知道你的服务器允许保留多久。连上服务器以后，这里才有别的选项。'**
  String get adminRetentionUnknown;

  /// Explains the switch whether new members see earlier chat messages. The mode is how people join: open, approval or invite.
  ///
  /// In zh, this message translates to:
  /// **'{mode, select, open{只限还没有到期的。群公告和群文件始终看得到。关掉以前发出的消息，服务器仍然允许新成员读取，只是 U社 不显示。} other{只限还没有到期的。群公告和群文件始终看得到。}}'**
  String adminHistoryText(String mode);

  /// A switch on the page adminManage.
  ///
  /// In zh, this message translates to:
  /// **'成员可以上传群文件'**
  String get adminUploads;

  /// Explains adminUploads.
  ///
  /// In zh, this message translates to:
  /// **'关掉以后，只有群主和管理员能上传。'**
  String get adminUploadsText;

  /// Row on the page adminManage, and title of the page that it opens.
  ///
  /// In zh, this message translates to:
  /// **'频道'**
  String get adminChannels;

  /// Explains adminChannels in the row.
  ///
  /// In zh, this message translates to:
  /// **'增加、改名、排序和删除'**
  String get adminChannelsRowText;

  /// Above the channels on the page adminChannels.
  ///
  /// In zh, this message translates to:
  /// **'点一个频道可以改名或者删除。按住右边的把手拖动，可以改顺序，所有成员看到的顺序都一样。'**
  String get adminChannelsText;

  /// Button on the page adminChannels, and title of the page that it opens.
  ///
  /// In zh, this message translates to:
  /// **'增加频道'**
  String get adminChannelAdd;

  /// On the page adminChannelAdd.
  ///
  /// In zh, this message translates to:
  /// **'所有成员会自动加入。频道的名称不加密。'**
  String get adminChannelAddText;

  /// Button: adds the channel on the page adminChannelAdd.
  ///
  /// In zh, this message translates to:
  /// **'增加'**
  String get adminChannelAddNow;

  /// Shown for a moment after a channel was added.
  ///
  /// In zh, this message translates to:
  /// **'频道加好了'**
  String get adminChannelAdded;

  /// Below adminChannelAdd when there can be no more channels, or the error after trying to add one.
  ///
  /// In zh, this message translates to:
  /// **'已经有 {max} 个频道，到了服务器的上限。'**
  String adminLimitChannels(int max);

  /// Title of the page on which the owner renames or deletes one channel.
  ///
  /// In zh, this message translates to:
  /// **'频道设置'**
  String get adminChannel;

  /// Label of the field for the name of a channel.
  ///
  /// In zh, this message translates to:
  /// **'频道名称'**
  String get adminChannelField;

  /// Error below the field for the name of a channel.
  ///
  /// In zh, this message translates to:
  /// **'已经有叫这个名字的频道了'**
  String get adminChannelTwice;

  /// On the page adminChannel, for the two channels that every community has. The kind is announcement or files.
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, announcement{群公告频道不能删除，可以改名和移动。} other{群文件不能删除，可以改名和移动。}}'**
  String adminChannelStays(String kind);

  /// Button on the page adminChannel.
  ///
  /// In zh, this message translates to:
  /// **'删除频道'**
  String get adminChannelDelete;

  /// Asks the owner before a channel is deleted.
  ///
  /// In zh, this message translates to:
  /// **'删除频道“{name}”？'**
  String adminChannelDeleteSure(String name);

  /// Below adminChannelDeleteSure.
  ///
  /// In zh, this message translates to:
  /// **'里面的消息一起从服务器上删掉，找不回来，所有成员也都看不到了。'**
  String get adminChannelDeleteText;

  /// Button: deletes the channel that adminChannelDeleteSure is about.
  ///
  /// In zh, this message translates to:
  /// **'删除'**
  String get adminChannelDeleteNow;

  /// Shown for a moment after a channel was deleted.
  ///
  /// In zh, this message translates to:
  /// **'频道已经删除'**
  String get adminChannelDeleted;

  /// In place of the page adminChannel after the channel was deleted elsewhere.
  ///
  /// In zh, this message translates to:
  /// **'这个频道已经没有了'**
  String get adminChannelGone;

  /// Row on the page adminManage, and title of the page that it opens: whether people find the community in the directory.
  ///
  /// In zh, this message translates to:
  /// **'社群目录'**
  String get adminListing;

  /// On the row adminListing while the community is in the directory.
  ///
  /// In zh, this message translates to:
  /// **'已上架'**
  String get adminListingOn;

  /// On the row adminListing while the community is not in the directory.
  ///
  /// In zh, this message translates to:
  /// **'没有上架'**
  String get adminListingOff;

  /// On the row adminListing while the public directory refuses the community that its owner has listed. The page says why.
  ///
  /// In zh, this message translates to:
  /// **'目录不收'**
  String get adminListingRefused;

  /// On the page adminListing.
  ///
  /// In zh, this message translates to:
  /// **'上架以后，任何人都能在“社群”页搜到它，看得到名称、简介、兴趣分类和标签。这些都不加密。'**
  String get adminListingText;

  /// Below what the community says in the directory, on the page adminListing.
  ///
  /// In zh, this message translates to:
  /// **'目录过一会儿才更新。有的内容要先由目录的运营者审核。'**
  String get adminListingSlow;

  /// Heading of the interests on the page adminListing. The owner chooses one.
  ///
  /// In zh, this message translates to:
  /// **'兴趣分类'**
  String get adminListingCategory;

  /// Below adminListingCategory while the app does not have them.
  ///
  /// In zh, this message translates to:
  /// **'还没有取到兴趣分类。连上网以后，这里会自己出现。'**
  String get adminListingCategoryNone;

  /// Heading of the tags on the page adminListing.
  ///
  /// In zh, this message translates to:
  /// **'标签（1 到 5 个）'**
  String get adminListingTags;

  /// Hint in the field for another tag.
  ///
  /// In zh, this message translates to:
  /// **'加一个标签'**
  String get adminListingTagField;

  /// Button at the end of the field for another tag.
  ///
  /// In zh, this message translates to:
  /// **'加上'**
  String get adminListingTagAdd;

  /// What the cross on a tag does.
  ///
  /// In zh, this message translates to:
  /// **'去掉这个标签'**
  String get adminListingTagOff;

  /// Error below the field for another tag.
  ///
  /// In zh, this message translates to:
  /// **'这个标签已经有了'**
  String get adminListingTagTwice;

  /// Row on the page adminListing: which language the community speaks.
  ///
  /// In zh, this message translates to:
  /// **'主要用的语言'**
  String get adminListingLang;

  /// Title of the notice about a listed community that the public directory has not answered yet.
  ///
  /// In zh, this message translates to:
  /// **'等目录回答'**
  String get adminAnswerWait;

  /// Below adminAnswerWait.
  ///
  /// In zh, this message translates to:
  /// **'一般几秒钟就有，这里会自己更新。'**
  String get adminAnswerWaitText;

  /// Title of the notice about a listed community that the public directory has. It must not say that people find it there now.
  ///
  /// In zh, this message translates to:
  /// **'目录收下了'**
  String get adminAnswerTaken;

  /// Below adminAnswerTaken. The directory does not say whether it is so for this community.
  ///
  /// In zh, this message translates to:
  /// **'有的社群要先由目录的运营者审核，审核以后才搜得到。'**
  String get adminAnswerTakenText;

  /// Title of the notice while the server of the community does not get through to the public directory.
  ///
  /// In zh, this message translates to:
  /// **'连不上目录'**
  String get adminAnswerNone;

  /// Below adminAnswerNone.
  ///
  /// In zh, this message translates to:
  /// **'服务器会自己再试，不用重新上架。'**
  String get adminAnswerNoneText;

  /// Title of the notice while the public directory does not get through to the server of the community.
  ///
  /// In zh, this message translates to:
  /// **'目录取不到社群的资料'**
  String get adminAnswerUnreachable;

  /// Below adminAnswerUnreachable.
  ///
  /// In zh, this message translates to:
  /// **'服务器会自己再试，不用重新上架。一直这样的话，请告诉服务器的运营者。'**
  String get adminAnswerUnreachableText;

  /// Title of the notice about a community that the public directory refused. The reason follows.
  ///
  /// In zh, this message translates to:
  /// **'目录不收这个社群'**
  String get adminAnswerRefused;

  /// Below adminAnswerRefused, where the official directory did it. The reason follows, and a button to how to appeal.
  ///
  /// In zh, this message translates to:
  /// **'目录的运营者把它去掉了，在目录里搜不到它。'**
  String get adminAnswerRemoved;

  /// Below adminAnswerRefused, where the directory of somebody else did it. The reason follows if they gave one.
  ///
  /// In zh, this message translates to:
  /// **'目录的运营者把它去掉了，在目录里搜不到它。觉得不对，或者已经改好了，可以请 {directory} 的运营者再看一次。不知道怎样找到他们，就问服务器的运营者。'**
  String adminAnswerRemovedBy(String directory);

  /// Below adminAnswerRefused, where the server does not say which directory did it or why.
  ///
  /// In zh, this message translates to:
  /// **'目录的运营者把它去掉了，在目录里搜不到它。要问原因，请找服务器的运营者。'**
  String get adminAnswerRemovedAsk;

  /// Below adminAnswerRefused.
  ///
  /// In zh, this message translates to:
  /// **'目录不收这台服务器上的社群，在目录里搜不到它。要问原因，请找服务器的运营者。'**
  String get adminAnswerServer;

  /// Below adminAnswerRefused.
  ///
  /// In zh, this message translates to:
  /// **'目录只收可以自己加入或者申请加入的社群。'**
  String get adminAnswerInvite;

  /// Below adminAnswerRefused, where the reason is something that the owner cannot change.
  ///
  /// In zh, this message translates to:
  /// **'改资料解决不了。要问原因，请找服务器的运营者。'**
  String get adminAnswerOther;

  /// The last line of a notice about a problem with the public directory.
  ///
  /// In zh, this message translates to:
  /// **'从 {time} 起就是这样。'**
  String adminAnswerSince(String time);

  /// Title of the notice about a community that its owner has taken out of the public directory, while the directory does not know that yet.
  ///
  /// In zh, this message translates to:
  /// **'目录里可能还有它'**
  String get adminAnswerStill;

  /// Below adminAnswerStill.
  ///
  /// In zh, this message translates to:
  /// **'目录还不知道已经下架，知道以前别人还可能搜到。服务器会自己接着告诉它。'**
  String get adminAnswerStillText;

  /// Title of the notice where a community cannot get into the public directory at all.
  ///
  /// In zh, this message translates to:
  /// **'这台服务器没有连接社群目录'**
  String get adminAnswerNoDirectory;

  /// Below adminAnswerNoDirectory.
  ///
  /// In zh, this message translates to:
  /// **'上架了别人也搜不到。想用目录，请告诉服务器的运营者。'**
  String get adminAnswerNoDirectoryText;

  /// Shown while the app cannot ask the server what the public directory makes of a listed community.
  ///
  /// In zh, this message translates to:
  /// **'还没有问到目录收了没有。连上网以后，这里会自己出现。'**
  String get adminAnswerUnknown;

  /// A language of a community in the directory. Of one that is not among these the tag shows.
  ///
  /// In zh, this message translates to:
  /// **'{tag, select, zhHans{中文（简体）} zhHant{中文（繁体）} en{英语} ja{日语} ko{韩语} es{西班牙语} fr{法语} de{德语} pt{葡萄牙语} ru{俄语} ar{阿拉伯语} vi{越南语} th{泰语} id{印尼语} other{{tag}}}'**
  String adminLanguage(String tag);

  /// Button on the page adminListing: puts the community into the directory.
  ///
  /// In zh, this message translates to:
  /// **'上架'**
  String get adminList;

  /// Shown for a moment after the community was put into the directory. What the directory makes of it stands on the page.
  ///
  /// In zh, this message translates to:
  /// **'已上架'**
  String get adminListed;

  /// Button on the page adminListing, and the one that confirms it.
  ///
  /// In zh, this message translates to:
  /// **'下架'**
  String get adminUnlist;

  /// Asks the owner before the community leaves the directory.
  ///
  /// In zh, this message translates to:
  /// **'从社群目录里下架？'**
  String get adminUnlistSure;

  /// Below adminUnlistSure.
  ///
  /// In zh, this message translates to:
  /// **'目录更新以后，别人就搜不到它了。有链接或者二维码的人还能找到它。'**
  String get adminUnlistText;

  /// Shown for a moment after the community left the directory.
  ///
  /// In zh, this message translates to:
  /// **'已下架'**
  String get adminUnlisted;

  /// Row on the page adminManage, and title of the page that it opens.
  ///
  /// In zh, this message translates to:
  /// **'转让社群'**
  String get adminTransfer;

  /// Explains adminTransfer in the row.
  ///
  /// In zh, this message translates to:
  /// **'让别的成员当群主'**
  String get adminTransferRowText;

  /// Below adminTransferSure.
  ///
  /// In zh, this message translates to:
  /// **'转让以后你是普通成员，不能再管理，也不能自己拿回来，只有新群主能再转让给你。'**
  String get adminTransferText;

  /// Above the members on the page adminTransfer. The server is that of the community.
  ///
  /// In zh, this message translates to:
  /// **'点一名成员来转让。只能转让给账号也在 {server} 的成员，因为社群跟着群主的账号走。'**
  String adminTransferWho(String server);

  /// On the page adminTransfer when no member can become the owner.
  ///
  /// In zh, this message translates to:
  /// **'没有可以转让的成员'**
  String get adminTransferNone;

  /// Below adminTransferNone. The server is that of the community.
  ///
  /// In zh, this message translates to:
  /// **'只能转让给账号也在 {server} 的成员，因为社群跟着群主的账号走。'**
  String adminTransferNoneText(String server);

  /// On the page about the member to whom the owner is about to hand the community.
  ///
  /// In zh, this message translates to:
  /// **'转让给“{name}”？'**
  String adminTransferSure(String name);

  /// Button: goes through with what adminTransferSure is about.
  ///
  /// In zh, this message translates to:
  /// **'转让'**
  String get adminTransferNow;

  /// Shown for a moment after the community was handed over.
  ///
  /// In zh, this message translates to:
  /// **'“{name}”现在是群主'**
  String adminTransferred(String name);

  /// Row on the page adminManage, title of the page that it opens, and the button on that page.
  ///
  /// In zh, this message translates to:
  /// **'解散社群'**
  String get adminDissolve;

  /// On the page adminDissolve.
  ///
  /// In zh, this message translates to:
  /// **'解散以后不能恢复'**
  String get adminDissolveOver;

  /// Below adminDissolveOver.
  ///
  /// In zh, this message translates to:
  /// **'所有成员都会退出，频道都会关闭，服务器上的消息和群文件都会删掉。上架了的话，也从社群目录里下架。成员手机上已经收到的还在。'**
  String get adminDissolveText;

  /// On the page adminDissolve, while the operator of the server is closing the community. Below the title communitiesClosing.
  ///
  /// In zh, this message translates to:
  /// **'想申诉的话，先不要自己解散：解散以后，申诉成功也恢复不了。'**
  String get adminDissolveAppeal;

  /// Next to a tick on the page adminDissolve, without which the button does nothing.
  ///
  /// In zh, this message translates to:
  /// **'我知道解散以后不能恢复'**
  String get adminDissolveKnow;

  /// Title of the page for the owner of a community that the operator of its server is closing. The name of the community stands below it.
  ///
  /// In zh, this message translates to:
  /// **'为什么被关闭'**
  String get adminClosingTitle;

  /// Row: when the operator began to close the community.
  ///
  /// In zh, this message translates to:
  /// **'开始关闭的时间'**
  String get adminClosingSince;

  /// Title of the note about appealing against the closing of a community.
  ///
  /// In zh, this message translates to:
  /// **'可以申诉'**
  String get adminClosingAppeal;

  /// How the owner of a community on the official server appeals, and until when: a date and a time.
  ///
  /// In zh, this message translates to:
  /// **'请在 {until} 以前写信来申诉，过了就解散，不能恢复。申诉成立的，社群恢复原样。地址和要写的内容都在官网上。'**
  String adminClosingAppealOfficial(String until);

  /// How the owner of a community on a self-hosted server appeals, and until when: a date and a time.
  ///
  /// In zh, this message translates to:
  /// **'这台服务器不是我们运营的，请在 {until} 以前直接找它的运营者，过了就解散，不能恢复。申诉成立的，社群恢复原样。'**
  String adminClosingAppealOwn(String until);

  /// After adminClosingAppealOfficial and adminClosingAppealOwn: what not to do while the owner can still appeal.
  ///
  /// In zh, this message translates to:
  /// **'在那以前不要自己解散社群：解散以后，申诉成功也恢复不了。'**
  String get adminClosingAppealKeep;

  /// Button, where a community is being closed or was taken off the directory: opens the page about reasons and appeals on the website.
  ///
  /// In zh, this message translates to:
  /// **'看理由和申诉的办法'**
  String get adminAppealHow;

  /// On the page adminClosingTitle, once the operator has called it off.
  ///
  /// In zh, this message translates to:
  /// **'不再关闭了'**
  String get adminClosingOver;

  /// Below adminClosingOver.
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者撤销了关闭，社群照常能用。'**
  String get adminClosingOverText;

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
