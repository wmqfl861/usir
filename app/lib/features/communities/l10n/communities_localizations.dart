// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'communities_localizations_en.dart';
import 'communities_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of CommunitiesLocalizations
/// returned by `CommunitiesLocalizations.of(context)`.
///
/// Applications need to include `CommunitiesLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/communities_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: CommunitiesLocalizations.localizationsDelegates,
///   supportedLocales: CommunitiesLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the CommunitiesLocalizations.supportedLocales
/// property.
abstract class CommunitiesLocalizations {
  CommunitiesLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static CommunitiesLocalizations of(BuildContext context) {
    return Localizations.of<CommunitiesLocalizations>(
      context,
      CommunitiesLocalizations,
    )!;
  }

  static const LocalizationsDelegate<CommunitiesLocalizations> delegate =
      _CommunitiesLocalizationsDelegate();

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

  /// Label of the Communities tab in the bottom navigation bar.
  ///
  /// In zh, this message translates to:
  /// **'社群'**
  String get communitiesTab;

  /// Title of the Communities page.
  ///
  /// In zh, this message translates to:
  /// **'社群'**
  String get communitiesTitle;

  /// Shown on the Communities page while the account belongs to no community.
  ///
  /// In zh, this message translates to:
  /// **'还没有加入社群'**
  String get communitiesEmpty;

  /// Below communitiesEmpty: how to join a community.
  ///
  /// In zh, this message translates to:
  /// **'可以在上面找公开的社群，也可以打开别人发来的社群链接，或者扫社群的二维码。'**
  String get communitiesEmptyHint;

  /// A line at the top of a page while the account can be read but not used, for example after a login on another phone.
  ///
  /// In zh, this message translates to:
  /// **'这台手机现在只能查看，不能加入社群，也不能发送。'**
  String get communitiesReadOnly;

  /// Heading of the communities that the user is invited to.
  ///
  /// In zh, this message translates to:
  /// **'邀请'**
  String get communitiesInvitations;

  /// Heading of the communities that the user is in.
  ///
  /// In zh, this message translates to:
  /// **'我的社群'**
  String get communitiesJoined;

  /// Heading of the communities that the user applied to, was turned down by, or whose server undid the joining.
  ///
  /// In zh, this message translates to:
  /// **'还没有加入'**
  String get communitiesPending;

  /// Heading of the communities that the user is out of since a few days without having left them: they were removed or banned, a server blocked the community, or it was dissolved. After some days these are in communitiesPast.
  ///
  /// In zh, this message translates to:
  /// **'不再是成员'**
  String get communitiesEnded;

  /// Row below the communities that opens those the user is no longer in, and the title of that page.
  ///
  /// In zh, this message translates to:
  /// **'以前的社群'**
  String get communitiesPast;

  /// Below communitiesPast: how many there are.
  ///
  /// In zh, this message translates to:
  /// **'{count} 个'**
  String communitiesPastCount(int count);

  /// Shown on the page of past communities when there are none any more, because the user joined them again.
  ///
  /// In zh, this message translates to:
  /// **'没有以前的社群'**
  String get communitiesNoPast;

  /// Stands for the name of a community whose name the app does not know.
  ///
  /// In zh, this message translates to:
  /// **'没有名字的社群'**
  String get communitiesNameless;

  /// What screen readers say for the number of unread messages of a community, and at the Communities tab for how much waits there.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条未读'**
  String communitiesUnread(int count);

  /// Button that starts creating a community, and the button that does it at the end.
  ///
  /// In zh, this message translates to:
  /// **'建立社群'**
  String get communitiesCreate;

  /// Heading of the first step of creating a community.
  ///
  /// In zh, this message translates to:
  /// **'给社群起个名字'**
  String get communitiesNewName;

  /// Explains communitiesNewName.
  ///
  /// In zh, this message translates to:
  /// **'名称和简介不加密。有社群链接的人都看得到名称。'**
  String get communitiesNewNameText;

  /// Label of the field for the name of a community.
  ///
  /// In zh, this message translates to:
  /// **'名称'**
  String get communitiesName;

  /// Label of the field for the description of a community.
  ///
  /// In zh, this message translates to:
  /// **'简介（可以不写）'**
  String get communitiesDescriptionField;

  /// Error at a field: the text is too long.
  ///
  /// In zh, this message translates to:
  /// **'最多 {max} 个字'**
  String communitiesTooLong(int max);

  /// Heading of the second step of creating a community.
  ///
  /// In zh, this message translates to:
  /// **'别人怎样加入？'**
  String get communitiesNewJoinMode;

  /// Explains communitiesModeOpen to the person who creates a community. The product requirements fix the first two parts of the Chinese sentence.
  ///
  /// In zh, this message translates to:
  /// **'任何人可加入，内容不加密：加入的人和服务器都看得到。'**
  String get communitiesNewOpenText;

  /// Explains communitiesModeApproval to the person who creates a community.
  ///
  /// In zh, this message translates to:
  /// **'端到端加密。有人申请时，由你或管理员决定。'**
  String get communitiesNewApprovalText;

  /// Explains communitiesModeInvite to the person who creates a community.
  ///
  /// In zh, this message translates to:
  /// **'端到端加密。只有你或管理员邀请的人能加入，别人搜不到。'**
  String get communitiesNewInviteText;

  /// Below the three ways to join: what can be changed later.
  ///
  /// In zh, this message translates to:
  /// **'前两种以后可以放进公开的社群目录，让别人搜到。\n端到端加密开了就关不掉：选了后两种，以后不能改成自由加入。'**
  String get communitiesNewJoinModeNote;

  /// Heading of the last step of creating a community.
  ///
  /// In zh, this message translates to:
  /// **'聊天消息保留多久？'**
  String get communitiesNewRetention;

  /// In place of the choice how long chat messages are kept, while the app does not know what the server allows.
  ///
  /// In zh, this message translates to:
  /// **'先按服务器的默认值来，以后可以改。'**
  String get communitiesNewRetentionDefault;

  /// Shown for a moment after a community was created.
  ///
  /// In zh, this message translates to:
  /// **'社群建好了'**
  String get communitiesCreated;

  /// Added to the error when the server did not answer while a community was being created.
  ///
  /// In zh, this message translates to:
  /// **'社群也可能已经建好了。什么都不改，再试一次，不会多建一个。'**
  String get communitiesCreateUnsure;

  /// What screen readers say for the sign of a community whose notifications are off.
  ///
  /// In zh, this message translates to:
  /// **'免打扰'**
  String get communitiesMuted;

  /// In a line about a community: the user owns it. Also the name of the role.
  ///
  /// In zh, this message translates to:
  /// **'群主'**
  String get communitiesOwnerLine;

  /// In a line about a community: the user is one of its admins. Also the name of the role.
  ///
  /// In zh, this message translates to:
  /// **'管理员'**
  String get communitiesAdminLine;

  /// The role of an ordinary member of a community.
  ///
  /// In zh, this message translates to:
  /// **'成员'**
  String get communitiesMemberLine;

  /// The mark of a community that people join freely. The product requirements fix the Chinese words.
  ///
  /// In zh, this message translates to:
  /// **'任何人可加入，内容不加密'**
  String get communitiesOpenMark;

  /// The mark of a community that is not open to everybody.
  ///
  /// In zh, this message translates to:
  /// **'端到端加密'**
  String get communitiesEncrypted;

  /// In a line about a community that the user manages: people applied to join.
  ///
  /// In zh, this message translates to:
  /// **'{count} 个申请等你审核'**
  String communitiesToReview(int count);

  /// In a line about a community that the user just joined: an admin's phone still has to hand over the channels with their earlier messages.
  ///
  /// In zh, this message translates to:
  /// **'正在等管理员交接频道'**
  String get communitiesHandover;

  /// In a line about a community, and the title of a notice.
  ///
  /// In zh, this message translates to:
  /// **'社群的服务器连不上'**
  String get communitiesServerDown;

  /// Where the user is with a community: somebody invited them.
  ///
  /// In zh, this message translates to:
  /// **'有人邀请你加入'**
  String get communitiesInvited;

  /// Where the user is with a community: their application waits.
  ///
  /// In zh, this message translates to:
  /// **'已申请，等管理员审核'**
  String get communitiesApplied;

  /// Where the user is with a community: an admin turned their application down.
  ///
  /// In zh, this message translates to:
  /// **'申请没有通过'**
  String get communitiesRejected;

  /// Where the user is with a community: a server undid the joining because of a limit.
  ///
  /// In zh, this message translates to:
  /// **'加入以后又被撤销'**
  String get communitiesUndone;

  /// Where the user is with a community: they were in it and left.
  ///
  /// In zh, this message translates to:
  /// **'已经退出'**
  String get communitiesLeft;

  /// Where the user is with a community: they withdrew their application, or an invitation ended.
  ///
  /// In zh, this message translates to:
  /// **'没有加入'**
  String get communitiesNotJoined;

  /// Where the user is with a community: the owner, an admin or the operator removed them.
  ///
  /// In zh, this message translates to:
  /// **'你被移出了社群'**
  String get communitiesRemoved;

  /// Where the user is with a community that they were in: one of the two servers does not deal with the community, or with the other server, any more.
  ///
  /// In zh, this message translates to:
  /// **'被服务器屏蔽了'**
  String get communitiesBlocked;

  /// Where the user is with a community: the owner, an admin or the operator banned them.
  ///
  /// In zh, this message translates to:
  /// **'你被社群拉黑了'**
  String get communitiesBanned;

  /// Where the user is with a community: it does not exist any more.
  ///
  /// In zh, this message translates to:
  /// **'社群已经解散'**
  String get communitiesDissolved;

  /// Row on the pages of a community.
  ///
  /// In zh, this message translates to:
  /// **'加入方式'**
  String get communitiesJoinMode;

  /// How people join a community: freely.
  ///
  /// In zh, this message translates to:
  /// **'自由加入'**
  String get communitiesModeOpen;

  /// Explains communitiesOpenMark.
  ///
  /// In zh, this message translates to:
  /// **'加入的人都看得到里面的内容，服务器也看得到。内容只在传输的时候加密。'**
  String get communitiesModeOpenText;

  /// How people join a community: they apply, and the owner or an admin approves.
  ///
  /// In zh, this message translates to:
  /// **'申请后审核'**
  String get communitiesModeApproval;

  /// Explains communitiesModeApproval.
  ///
  /// In zh, this message translates to:
  /// **'群主或管理员同意以后才能加入。服务器看不到里面的内容。'**
  String get communitiesModeApprovalText;

  /// How people join a community: only when the owner or an admin invites them.
  ///
  /// In zh, this message translates to:
  /// **'仅限邀请'**
  String get communitiesModeInvite;

  /// Explains communitiesModeInvite.
  ///
  /// In zh, this message translates to:
  /// **'只有群主或管理员邀请的人才能加入。服务器看不到里面的内容。'**
  String get communitiesModeInviteText;

  /// Title of the page of a community that the user is not in.
  ///
  /// In zh, this message translates to:
  /// **'社群'**
  String get communitiesCommunity;

  /// Row on the pages of a community: the server it is on.
  ///
  /// In zh, this message translates to:
  /// **'所在服务器'**
  String get communitiesServer;

  /// Row on the page of a link: the ID of the community, which a tap copies.
  ///
  /// In zh, this message translates to:
  /// **'社群编号'**
  String get communitiesId;

  /// Row on the pages of a community: how many members it has.
  ///
  /// In zh, this message translates to:
  /// **'成员'**
  String get communitiesMembers;

  /// How many members a community has.
  ///
  /// In zh, this message translates to:
  /// **'{count} 人'**
  String communitiesMemberCount(int count);

  /// Heading above the description of a community.
  ///
  /// In zh, this message translates to:
  /// **'简介'**
  String get communitiesDescription;

  /// Row on the page of a community that the user is not in: since when that is so.
  ///
  /// In zh, this message translates to:
  /// **'时间'**
  String get communitiesWhen;

  /// Why an admin turned an application down, or removed or banned the user.
  ///
  /// In zh, this message translates to:
  /// **'理由：{reason}'**
  String communitiesReason(String reason);

  /// Says that the operator of the server did something to the user's membership, not the owner or an admin. The product requirements fix the Chinese words.
  ///
  /// In zh, this message translates to:
  /// **'由服务器运营者执行'**
  String get communitiesByOperator;

  /// Why the user is out of a community. communitiesBlockedText follows.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器屏蔽了这个社群。'**
  String get communitiesBlockedHere;

  /// Why the user is out of a community. communitiesBlockedText follows.
  ///
  /// In zh, this message translates to:
  /// **'这个社群在 {server} 上，你的服务器不再和那台服务器来往。'**
  String communitiesBlockedServerHere(String server);

  /// Why the user is out of a community. communitiesBlockedText follows.
  ///
  /// In zh, this message translates to:
  /// **'这个社群在 {server} 上，那台服务器不再和你的服务器来往。'**
  String communitiesBlockedServerThere(String server);

  /// Follows the reason why the user is out of a community that a server blocked. The phone does not hear of the block being lifted. The placeholder is communitiesJoinAgain, the button below.
  ///
  /// In zh, this message translates to:
  /// **'社群里没有人移出你。屏蔽取消以后就能再加入，可以点“{again}”试试。'**
  String communitiesBlockedText(String again);

  /// On the page for joining, above the button. That server shows the community to anybody, also while it does not deal with the user's server.
  ///
  /// In zh, this message translates to:
  /// **'你不在里面了，是因为 {server} 不再和你的服务器来往。现在怎么样，要加入时才知道。'**
  String communitiesBlockedBefore(String server);

  /// On the page for joining, above the button. Nobody tells the phone when the ban is lifted.
  ///
  /// In zh, this message translates to:
  /// **'你被这个社群拉黑过。现在有没有解除，要加入时才知道。'**
  String get communitiesBannedBefore;

  /// On the page of a community that the user is no longer in.
  ///
  /// In zh, this message translates to:
  /// **'以前收到的内容还在这台手机上。'**
  String get communitiesKept;

  /// Shown on the page of a community after it went off the list, such as when an invitation was taken back.
  ///
  /// In zh, this message translates to:
  /// **'这个社群不在你的列表里了'**
  String get communitiesGone;

  /// Title of the question before the app asks the server of a community that somebody's link names.
  ///
  /// In zh, this message translates to:
  /// **'这个社群在别的服务器上'**
  String get communitiesAsk;

  /// Explains communitiesAsk.
  ///
  /// In zh, this message translates to:
  /// **'要看它的资料，得去问 {server}。那台服务器会知道有人打开了这个链接，还有这个人用的是哪台服务器。链接要是专门发给你的，它就知道是你。'**
  String communitiesAskText(String server);

  /// Button that agrees to asking the other server.
  ///
  /// In zh, this message translates to:
  /// **'继续'**
  String get communitiesGoOn;

  /// Heading above the question that the community asks people who apply.
  ///
  /// In zh, this message translates to:
  /// **'入群问题'**
  String get communitiesQuestion;

  /// Label of the field for the answer to the question.
  ///
  /// In zh, this message translates to:
  /// **'你的回答'**
  String get communitiesAnswer;

  /// Below the field for the answer to the question.
  ///
  /// In zh, this message translates to:
  /// **'回答不加密，除了审核的人，社群里别的人和经手的服务器也可能看到。申请处理完或者撤回以后就删掉。'**
  String get communitiesAnswerSeen;

  /// Below the button that joins a community.
  ///
  /// In zh, this message translates to:
  /// **'加入以后，社群里的人会看到你的名字和头像，也查得到你的账号 ID。'**
  String get communitiesJoinSeen;

  /// Below the button that applies to a community.
  ///
  /// In zh, this message translates to:
  /// **'审核的人会看到你的名字和账号 ID，社群里别的人也查得到。'**
  String get communitiesApplySeen;

  /// For a user whose account has no name, above the button that joins, accepts or makes a community. The name is what the app shows for a member without a name.
  ///
  /// In zh, this message translates to:
  /// **'社群里的人看到的是“{name}”。可以先起一个名字，也可以进了社群以后，设一个只用在那里的昵称。'**
  String communitiesOwnNameless(String name);

  /// Button that joins an open community.
  ///
  /// In zh, this message translates to:
  /// **'加入'**
  String get communitiesJoin;

  /// Button that applies to a community.
  ///
  /// In zh, this message translates to:
  /// **'申请加入'**
  String get communitiesApply;

  /// Shown for a moment after joining a community.
  ///
  /// In zh, this message translates to:
  /// **'已加入'**
  String get communitiesJoinedNow;

  /// Shown for a moment after applying to a community.
  ///
  /// In zh, this message translates to:
  /// **'申请已发出'**
  String get communitiesAppliedNow;

  /// Title of the hint on the page of a community that only invited people can join.
  ///
  /// In zh, this message translates to:
  /// **'要先收到邀请'**
  String get communitiesInviteOnly;

  /// Explains communitiesInviteOnly.
  ///
  /// In zh, this message translates to:
  /// **'把你自己的二维码或链接发给这个社群的群主或管理员，请他们邀请你。'**
  String get communitiesInviteOnlyText;

  /// Button in the hint communitiesInviteOnly: opens the user's own QR code and link.
  ///
  /// In zh, this message translates to:
  /// **'打开我的二维码'**
  String get communitiesOwnCode;

  /// Title of the hint on the page of a community that has as many members as its server allows.
  ///
  /// In zh, this message translates to:
  /// **'已经满员'**
  String get communitiesFull;

  /// Explains communitiesFull for an open community.
  ///
  /// In zh, this message translates to:
  /// **'这个社群最多 {max} 人，要等有人退出才能加入。'**
  String communitiesFullText(int max);

  /// Explains communitiesFull for a community with applications.
  ///
  /// In zh, this message translates to:
  /// **'这个社群最多 {max} 人。你可以现在申请，要等有人退出才能通过。'**
  String communitiesFullApplyText(int max);

  /// On the page of a link to a community that the user is in.
  ///
  /// In zh, this message translates to:
  /// **'你已经在这个社群里了。'**
  String get communitiesIsMember;

  /// On the page of a link to a community that the user is invited to.
  ///
  /// In zh, this message translates to:
  /// **'你已经收到这个社群的邀请。'**
  String get communitiesIsInvited;

  /// On the page of a link to a community that the user applied to.
  ///
  /// In zh, this message translates to:
  /// **'你已经申请了，正在等审核。'**
  String get communitiesIsApplied;

  /// Button on the page of a link to a community that the user is in.
  ///
  /// In zh, this message translates to:
  /// **'打开社群'**
  String get communitiesOpen;

  /// Button on the page of a link to a community that the user is invited to.
  ///
  /// In zh, this message translates to:
  /// **'查看邀请'**
  String get communitiesOpenInvitation;

  /// Button on the page of a link to a community that the user applied to.
  ///
  /// In zh, this message translates to:
  /// **'查看申请'**
  String get communitiesOpenApplication;

  /// On the page of an invitation.
  ///
  /// In zh, this message translates to:
  /// **'接受以后，社群里的人会看到你的名字和头像，也查得到你的账号 ID。'**
  String get communitiesInvitedText;

  /// Title of the warning on the page of an invitation.
  ///
  /// In zh, this message translates to:
  /// **'没有核实过'**
  String get communitiesUnchecked;

  /// Explains communitiesUnchecked.
  ///
  /// In zh, this message translates to:
  /// **'这里的名称、简介、服务器、加入方式和邀请人的名字都是对方写的。接受之前，App 不会去取那边的任何内容。'**
  String get communitiesUncheckedText;

  /// Heading above the description that came with an invitation.
  ///
  /// In zh, this message translates to:
  /// **'对方写的简介'**
  String get communitiesTheirDescription;

  /// Button that accepts an invitation.
  ///
  /// In zh, this message translates to:
  /// **'接受邀请'**
  String get communitiesAccept;

  /// Button that declines an invitation.
  ///
  /// In zh, this message translates to:
  /// **'拒绝'**
  String get communitiesDecline;

  /// Title of the question before an invitation is declined.
  ///
  /// In zh, this message translates to:
  /// **'拒绝这个邀请？'**
  String get communitiesDeclineTitle;

  /// Explains communitiesDeclineTitle.
  ///
  /// In zh, this message translates to:
  /// **'对方以后还可以再邀请你。'**
  String get communitiesDeclineText;

  /// Shown for a moment after an invitation was declined.
  ///
  /// In zh, this message translates to:
  /// **'已拒绝'**
  String get communitiesDeclined;

  /// Row on the page of an invitation: the name of who sent it. They chose it themselves.
  ///
  /// In zh, this message translates to:
  /// **'邀请人'**
  String get communitiesInviter;

  /// Button on the page of an invitation: blocks the account that sent it and declines the invitation.
  ///
  /// In zh, this message translates to:
  /// **'拉黑邀请人'**
  String get communitiesBlockInviter;

  /// Follows what blocking does in the question before communitiesBlockInviter blocks. The way to report the community is on the same page.
  ///
  /// In zh, this message translates to:
  /// **'对方也不能再邀请你。这个邀请会一起拒绝。要举报的话，先举报再拉黑。'**
  String get communitiesBlockInviterText;

  /// On the page of an application that waits.
  ///
  /// In zh, this message translates to:
  /// **'没有通过的话，消息不一定送得到你这里。等了很久没有结果，可以撤回，再申请一次。'**
  String get communitiesAppliedText;

  /// Button that withdraws an application.
  ///
  /// In zh, this message translates to:
  /// **'撤回申请'**
  String get communitiesWithdraw;

  /// Title of the question before an application is withdrawn.
  ///
  /// In zh, this message translates to:
  /// **'撤回申请？'**
  String get communitiesWithdrawTitle;

  /// Explains communitiesWithdrawTitle.
  ///
  /// In zh, this message translates to:
  /// **'撤回以后可以再申请。'**
  String get communitiesWithdrawText;

  /// Shown for a moment after an application was withdrawn.
  ///
  /// In zh, this message translates to:
  /// **'已撤回'**
  String get communitiesWithdrawn;

  /// On the page of an application that was turned down.
  ///
  /// In zh, this message translates to:
  /// **'可以重新申请。'**
  String get communitiesRejectedText;

  /// Explains communitiesNotJoined on the page of the community.
  ///
  /// In zh, this message translates to:
  /// **'你撤回了申请，或者邀请已经失效。'**
  String get communitiesNotJoinedText;

  /// Explains communitiesDissolved on the page of the community.
  ///
  /// In zh, this message translates to:
  /// **'频道都已经关闭，不能再加入。'**
  String get communitiesDissolvedText;

  /// Button on the page of an application that was turned down.
  ///
  /// In zh, this message translates to:
  /// **'重新申请'**
  String get communitiesApplyAgain;

  /// Button on the page of a community that the user left or was removed from: opens the page for joining it.
  ///
  /// In zh, this message translates to:
  /// **'再次加入'**
  String get communitiesJoinAgain;

  /// Button on the page of a community whose server undid the joining.
  ///
  /// In zh, this message translates to:
  /// **'再试一次'**
  String get communitiesTryAgain;

  /// Why the joining was undone, when the app does not know.
  ///
  /// In zh, this message translates to:
  /// **'服务器没有说明原因，过一会儿可以再试。'**
  String get communitiesUndoneUnknown;

  /// On the page of a community that banned the user, above the button communitiesTryAgain. Nobody tells the phone when the ban is lifted.
  ///
  /// In zh, this message translates to:
  /// **'解除拉黑以后才能再加入。现在有没有解除，要试一次才知道。'**
  String get communitiesBannedText;

  /// Title of the page about a community that the user is in.
  ///
  /// In zh, this message translates to:
  /// **'社群资料'**
  String get communitiesProfile;

  /// Title of the page with the QR code and the link of a community, and what screen readers say for the code.
  ///
  /// In zh, this message translates to:
  /// **'社群的二维码'**
  String get communitiesCode;

  /// Row on the page about a community: opens the page with its QR code and its link.
  ///
  /// In zh, this message translates to:
  /// **'二维码和链接'**
  String get communitiesCodeRow;

  /// Explains communitiesCodeRow.
  ///
  /// In zh, this message translates to:
  /// **'转给想加入的人'**
  String get communitiesCodeRowText;

  /// Below the QR code of a community that everybody can join.
  ///
  /// In zh, this message translates to:
  /// **'扫码或者打开链接的人可以直接加入。'**
  String get communitiesCodeOpen;

  /// Below the QR code of a community that people apply to.
  ///
  /// In zh, this message translates to:
  /// **'扫码或者打开链接的人可以申请加入，群主或管理员同意以后才能进来。'**
  String get communitiesCodeApproval;

  /// Below the QR code of a community that people have to be invited to.
  ///
  /// In zh, this message translates to:
  /// **'扫码或者打开链接，只能看到社群的资料。想加入的人要把自己的二维码或链接交给群主或管理员，由他们邀请。'**
  String get communitiesCodeInvite;

  /// Below the button that copies the link of a community.
  ///
  /// In zh, this message translates to:
  /// **'拿到链接的人都看得到社群的名称、头像和成员数。'**
  String get communitiesCodeLink;

  /// Row on the page about a community.
  ///
  /// In zh, this message translates to:
  /// **'我的身份'**
  String get communitiesRole;

  /// Row on the page about a community: for how long its server keeps the messages of the chat channels.
  ///
  /// In zh, this message translates to:
  /// **'聊天消息保留'**
  String get communitiesRetention;

  /// Value of communitiesRetention.
  ///
  /// In zh, this message translates to:
  /// **'{days} 天'**
  String communitiesRetentionDays(int days);

  /// Explains communitiesRetention.
  ///
  /// In zh, this message translates to:
  /// **'到期以后，服务器上的聊天消息就删掉了，别的服务器可能删得更早。群公告和群文件一直留到群主删除。'**
  String get communitiesRetentionText;

  /// Row on the page about a community.
  ///
  /// In zh, this message translates to:
  /// **'新成员能看到加入前的聊天'**
  String get communitiesHistory;

  /// Value of communitiesHistory.
  ///
  /// In zh, this message translates to:
  /// **'能'**
  String get communitiesYes;

  /// Value of communitiesHistory.
  ///
  /// In zh, this message translates to:
  /// **'不能'**
  String get communitiesNo;

  /// In a line about a community, and the title of a warning: the account that set up its rooms has a device, which it should never have.
  ///
  /// In zh, this message translates to:
  /// **'服务器的服务账号有异常'**
  String get communitiesServiceDevice;

  /// Explains communitiesServiceDevice.
  ///
  /// In zh, this message translates to:
  /// **'建立这个社群的服务账号不该有自己的设备，现在却多了一台：可能有人用它登录了，也可能是服务器编出来的。App 不给它密钥，加密的消息它读不到。'**
  String get communitiesServiceDeviceText;

  /// The title of a warning: accounts are in channels of the community, but not in the community itself.
  ///
  /// In zh, this message translates to:
  /// **'频道里有不在社群里的账号'**
  String get communitiesOutsiders;

  /// Explains communitiesOutsiders. Listed is yes when the accounts are below it, which only the owner and admins see.
  ///
  /// In zh, this message translates to:
  /// **'成员列表里没有它们。App 不给它们密钥，加密的消息它们读不到。可能是服务器还没有把退出的人移出频道，也可能是服务器把它们放进来的。一直这样的话，{listed, select, yes{请问问服务器的运营者} other{请告诉群主或管理员，他们看得到是哪些账号}}。'**
  String communitiesOutsidersText(String listed);

  /// Below the first account IDs of communitiesOutsiders, which only the owner and admins see: how many more there are.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, other{还有 {count} 个账号}}'**
  String communitiesOutsidersMore(int count);

  /// For a community that the operator of its server is closing: title of what the pages about it say, and a line in the list of communities.
  ///
  /// In zh, this message translates to:
  /// **'社群正在关闭'**
  String get communitiesClosing;

  /// Above the channels of a community that is being closed. The time is when it is dissolved.
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者正在关闭这个社群，{time} 解散，在那之前可能撤销'**
  String communitiesClosingBanner(String time);

  /// Below communitiesClosing. The time is when the community is dissolved.
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者正在关闭它，{time} 解散，在那之前可能撤销。'**
  String communitiesClosingText(String time);

  /// After communitiesClosingText, for a member.
  ///
  /// In zh, this message translates to:
  /// **'现在谁也不能发言和改设置，以前的内容还能看。'**
  String get communitiesClosingInside;

  /// Button below communitiesClosingInside, for the owner alone: opens the page that says why the operator is closing the community.
  ///
  /// In zh, this message translates to:
  /// **'看原因和怎样申诉'**
  String get communitiesClosingWhy;

  /// After communitiesClosingText, for somebody who wants to join.
  ///
  /// In zh, this message translates to:
  /// **'现在不能加入，也不能申请。'**
  String get communitiesClosingOutside;

  /// Title of the page that says why the operator of a community's server deleted what the user sent there, a message or a group file.
  ///
  /// In zh, this message translates to:
  /// **'为什么被删除'**
  String get communitiesDeletionTitle;

  /// On that page, title of the note at its beginning.
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者删除了你发的内容'**
  String get communitiesDeletionBy;

  /// Below communitiesDeletionBy: when the user sent it, a date and a time, and the community's server.
  ///
  /// In zh, this message translates to:
  /// **'你 {time} 在这个社群里发的那一条，被 {server} 的运营者删除了，恢复不了。'**
  String communitiesDeletionGone(String time, String server);

  /// In place of communitiesDeletionGone when it was encrypted.
  ///
  /// In zh, this message translates to:
  /// **'你 {time} 发的这一条，被 {server} 的运营者从服务器上删除了，恢复不了。已经收到它的手机上还留着。'**
  String communitiesDeletionKept(String time, String server);

  /// On that page, the title of when the operator deleted it.
  ///
  /// In zh, this message translates to:
  /// **'删除的时间'**
  String get communitiesDeletionAt;

  /// On that page, in place of the reason: the server of the user's account does not know it, for example because the community is on another server, whose name this gives.
  ///
  /// In zh, this message translates to:
  /// **'问不到理由。可以去问 {server} 的运营者。'**
  String communitiesDeletionUnknown(String server);

  /// On that page, title of the note about appealing.
  ///
  /// In zh, this message translates to:
  /// **'可以申诉'**
  String get communitiesDeletionAppeal;

  /// How the user appeals when the community is on the official server.
  ///
  /// In zh, this message translates to:
  /// **'觉得删错了，可以写信来申诉。删掉的恢复不了；申诉成立的，你可以再发一次。地址和要写的内容都在官网上。'**
  String get communitiesDeletionAppealOfficial;

  /// How the user appeals when the community is on a self-hosted server.
  ///
  /// In zh, this message translates to:
  /// **'觉得删错了，可以去找 {server} 的运营者，那台服务器不是我们运营的。删掉的恢复不了；运营者同意的，你可以再发一次。'**
  String communitiesDeletionAppealOwn(String server);

  /// Button below communitiesDeletionAppealOfficial: opens the page about reasons and appeals on the website.
  ///
  /// In zh, this message translates to:
  /// **'看理由和申诉的办法'**
  String get communitiesDeletionAppealHow;

  /// Explains communitiesServerDown.
  ///
  /// In zh, this message translates to:
  /// **'别的服务器上的成员之间还能聊天。加入、邀请和改设置，要等它恢复。'**
  String get communitiesServerDownText;

  /// Switch on the page about a community: no notifications for its messages.
  ///
  /// In zh, this message translates to:
  /// **'免打扰'**
  String get communitiesMute;

  /// Explains communitiesMute.
  ///
  /// In zh, this message translates to:
  /// **'这个社群有新消息时不提醒，未读数照常显示。'**
  String get communitiesMuteText;

  /// Switch below communitiesMute, only in communities that are not encrypted.
  ///
  /// In zh, this message translates to:
  /// **'有人 @ 我时仍然提醒'**
  String get communitiesMentions;

  /// Row that leaves the community.
  ///
  /// In zh, this message translates to:
  /// **'退出社群'**
  String get communitiesLeave;

  /// Title of the question before the user leaves a community.
  ///
  /// In zh, this message translates to:
  /// **'退出“{name}”？'**
  String communitiesLeaveTitle(String name);

  /// Explains communitiesLeaveTitle for an open community.
  ///
  /// In zh, this message translates to:
  /// **'以前收到的内容留在这台手机上，以后的消息不再收到。你随时可以再加入。'**
  String get communitiesLeaveOpenText;

  /// Explains communitiesLeaveTitle for a community that is not open.
  ///
  /// In zh, this message translates to:
  /// **'以前收到的内容留在这台手机上，以后的消息不再收到。想回来，要重新申请或者等人邀请。'**
  String get communitiesLeaveText;

  /// Button that leaves the community.
  ///
  /// In zh, this message translates to:
  /// **'退出'**
  String get communitiesLeaveNow;

  /// Shown for a moment after the user left a community.
  ///
  /// In zh, this message translates to:
  /// **'已退出'**
  String get communitiesLeftNow;

  /// On the page about a community that the user owns, in place of communitiesLeave.
  ///
  /// In zh, this message translates to:
  /// **'群主不能退出，要先把社群转让给别人，或者解散它。'**
  String get communitiesOwnerStays;

  /// In place of communitiesOwnerStays while the operator of the server is closing the community: it cannot be handed over then.
  ///
  /// In zh, this message translates to:
  /// **'群主不能退出，不过现在就可以解散它。'**
  String get communitiesOwnerStaysClosing;

  /// Title of the page of a community whose channels do not exist yet: its server is still setting it up.
  ///
  /// In zh, this message translates to:
  /// **'频道还没有准备好'**
  String get communitiesNoChannels;

  /// In place of the messages of a channel that the server has not set up yet.
  ///
  /// In zh, this message translates to:
  /// **'这个频道还没有准备好'**
  String get communitiesChannelComing;

  /// Explains communitiesNoChannels and communitiesChannelComing.
  ///
  /// In zh, this message translates to:
  /// **'服务器还在建立，好了以后会自动出现在这里。'**
  String get communitiesComingText;

  /// Stands for the name of a channel that has nothing to read in it.
  ///
  /// In zh, this message translates to:
  /// **'没有名字的频道'**
  String get communitiesChannelNameless;

  /// Shown for a moment when the channel that the user looks at was deleted.
  ///
  /// In zh, this message translates to:
  /// **'频道“{name}”已经没有了'**
  String communitiesChannelGone(String name);

  /// What screen readers say for the sign beside the name of a channel that the user waits to get into.
  ///
  /// In zh, this message translates to:
  /// **'还没有进入'**
  String get communitiesNotIn;

  /// In place of the messages of a channel that the user is about to join.
  ///
  /// In zh, this message translates to:
  /// **'正在进入这个频道'**
  String get communitiesEntering;

  /// Explains communitiesEntering, in place of the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'一般几秒就好。一直没有进去的话，看看手机有没有连上网。'**
  String get communitiesEnteringText;

  /// In place of the messages of a chat channel of an encrypted community that the user waits to get into.
  ///
  /// In zh, this message translates to:
  /// **'还没有进入这个频道'**
  String get communitiesWaitingChat;

  /// Explains communitiesWaitingChat, in place of the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'要等一位管理员打开 U社，把你加入之前的消息交给你。等到 {time} 还没有的话，你会自动进入，只是看不到那些消息。'**
  String communitiesWaitingChatText(String time);

  /// In place of the announcements of an encrypted community that the user waits for.
  ///
  /// In zh, this message translates to:
  /// **'还看不到群公告'**
  String get communitiesWaitingNews;

  /// Explains communitiesWaitingNews, below it.
  ///
  /// In zh, this message translates to:
  /// **'要等一位管理员打开 U社，把以前的群公告交给你。没有交接之前会一直等，你不用做什么。'**
  String get communitiesWaitingNewsText;

  /// In place of the group files of an encrypted community that the user waits for.
  ///
  /// In zh, this message translates to:
  /// **'还看不到群文件'**
  String get communitiesWaitingFiles;

  /// Explains communitiesWaitingFiles, below it.
  ///
  /// In zh, this message translates to:
  /// **'要等一位管理员打开 U社，把以前的群文件交给你。没有交接之前会一直等，你不用做什么。'**
  String get communitiesWaitingFilesText;

  /// In the empty field for writing in the announcements channel of a community.
  ///
  /// In zh, this message translates to:
  /// **'发群公告'**
  String get communitiesWriteNews;

  /// Button on the page of a community that the user was in: opens its channels with the messages that the phone still has.
  ///
  /// In zh, this message translates to:
  /// **'看留在手机上的内容'**
  String get communitiesKeptOpen;

  /// Button on the page of a community that the user is out of: deletes everything that the phone has of it, and takes it off the list. Nothing changes for anybody else.
  ///
  /// In zh, this message translates to:
  /// **'从手机上删除'**
  String get communitiesDelete;

  /// Title of the question before that.
  ///
  /// In zh, this message translates to:
  /// **'从手机上删除“{name}”？'**
  String communitiesDeleteTitle(String name);

  /// Explains communitiesDeleteTitle for a community that the user was in.
  ///
  /// In zh, this message translates to:
  /// **'聊天记录会从这台手机上删掉，找不回来。别的成员不受影响。'**
  String get communitiesDeleteText;

  /// Explains communitiesDeleteTitle for a community that the user never got into, for example because the application was turned down.
  ///
  /// In zh, this message translates to:
  /// **'它会从你的社群列表里去掉。这台手机上没有它的聊天记录。'**
  String get communitiesDeleteRowText;

  /// Button that deletes the community from the phone.
  ///
  /// In zh, this message translates to:
  /// **'删除'**
  String get communitiesDeleteNow;

  /// Shown for a moment after the user deleted a community from the phone.
  ///
  /// In zh, this message translates to:
  /// **'已删除'**
  String get communitiesDeleted;

  /// In place of the field for writing in the channels of a community that the user was in.
  ///
  /// In zh, this message translates to:
  /// **'你不在这个社群里，这里只有留在手机上的内容。'**
  String get communitiesKeptPanel;

  /// Shown in the channel for group files while there are none.
  ///
  /// In zh, this message translates to:
  /// **'还没有群文件'**
  String get communitiesFilesNone;

  /// Below communitiesFilesNone.
  ///
  /// In zh, this message translates to:
  /// **'上传到这里的文件一直保留，直到上传的人、群主或管理员删除。'**
  String get communitiesFilesNoneText;

  /// Button below the group files.
  ///
  /// In zh, this message translates to:
  /// **'上传文件'**
  String get communitiesFilesUpload;

  /// Below communitiesFilesUpload.
  ///
  /// In zh, this message translates to:
  /// **'每个文件最大 {limit}'**
  String communitiesFilesUploadLimit(String limit);

  /// Below the group files while older ones are on their way.
  ///
  /// In zh, this message translates to:
  /// **'正在取更早的文件'**
  String get communitiesFilesOlder;

  /// Below the group files, when older ones did not arrive; a tap tries again.
  ///
  /// In zh, this message translates to:
  /// **'没有取到更早的文件，点这里再试'**
  String get communitiesFilesOlderFailed;

  /// In place of the group files on a phone that is not logged in any more, when it has none.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上没有群文件'**
  String get communitiesPhoneNoFiles;

  /// Below the group files on a phone that is not logged in any more: nothing comes to it.
  ///
  /// In zh, this message translates to:
  /// **'更早的文件不在这台手机上'**
  String get communitiesPhoneOlderFiles;

  /// A line between the group files. The first file below it was handed over by an admin or came with the key backup.
  ///
  /// In zh, this message translates to:
  /// **'下面的文件在这台手机来到这里之前就有了，App 核实不了是谁上传的。'**
  String get communitiesFilesHandedOver;

  /// A line in the list of files, the newest of which come first: below the last of those that the line before this one is about.
  ///
  /// In zh, this message translates to:
  /// **'从这里往下的文件，App 又能核实是谁上传的了。'**
  String get communitiesFilesHandedOverTo;

  /// On a group file that came with an old backup file.
  ///
  /// In zh, this message translates to:
  /// **'来自更换密钥之前的备份，核实不了是谁上传的'**
  String get communitiesFilesOldBackup;

  /// Below an encrypted group file that the operator of the community's server deleted there. Phones that have it keep it.
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者已经把它从服务器上删除了'**
  String get communitiesFilesDeletedByOperator;

  /// In place of the name of a group file of the user that the operator of the community's server deleted.
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者删除了你的一个文件'**
  String get communitiesFilesDeletedOwn;

  /// What the user can do with such a file: open the page that says why the operator deleted it.
  ///
  /// In zh, this message translates to:
  /// **'看为什么'**
  String get communitiesFilesWhy;

  /// In place of a group file that this phone cannot decrypt yet.
  ///
  /// In zh, this message translates to:
  /// **'这个文件的密钥还没有到，到了会自动显示'**
  String get communitiesFilesKeyMissing;

  /// In place of a group file in a channel whose key this phone does not have, and that was sent before the user joined or right afterwards, or before they logged in on this phone, such as after they had lost another one: the phone that sent it did not know that there was this one to give the key to. The key may still come with the history that an admin hands over, or never.
  ///
  /// In zh, this message translates to:
  /// **'发这个文件时，你还没有进来或者刚进来，或者还没有在这台手机上登录，所以打不开。一直这样的话，可以请对方再发一次'**
  String get communitiesFilesNotThereYet;

  /// In place of a group file that this phone cannot read.
  ///
  /// In zh, this message translates to:
  /// **'这里有一个文件，它的信息损坏了，读不出来'**
  String get communitiesFilesDamaged;

  /// In place of a group file of an encrypted community that came unencrypted.
  ///
  /// In zh, this message translates to:
  /// **'有一个文件没有加密，不能确定是谁上传的，所以 App 不打开它'**
  String get communitiesFilesNotEncrypted;

  /// In place of a group file whose sender cannot be told.
  ///
  /// In zh, this message translates to:
  /// **'有一个文件来自没有经过核实的设备，不能确定是谁上传的，所以 App 不打开它'**
  String get communitiesFilesUnknownDevice;

  /// Asked before a photo or a video goes up from which the app cannot take out where it was taken.
  ///
  /// In zh, this message translates to:
  /// **'原样上传“{name}”？'**
  String communitiesFilesAsItIs(String name);

  /// Explains communitiesFilesAsItIs.
  ///
  /// In zh, this message translates to:
  /// **'照片和视频里常常写着拍摄的位置和时间。这个文件里的，App 去不掉。上传以后，社群里的人都拿得到。'**
  String get communitiesFilesAsItIsText;

  /// Button that agrees to communitiesFilesAsItIs.
  ///
  /// In zh, this message translates to:
  /// **'原样上传'**
  String get communitiesFilesAsItIsConfirm;

  /// About a group file, above what the user can do with it.
  ///
  /// In zh, this message translates to:
  /// **'{name} 上传于 {time}'**
  String communitiesFilesUploaded(String name, String time);

  /// Takes back a group file that the user is uploading.
  ///
  /// In zh, this message translates to:
  /// **'停止上传'**
  String get communitiesFilesStopUpload;

  /// Takes a group file off the list that could not be uploaded.
  ///
  /// In zh, this message translates to:
  /// **'不传了'**
  String get communitiesFilesForget;

  /// What the user can do with a group file that is an image.
  ///
  /// In zh, this message translates to:
  /// **'看图片'**
  String get communitiesFilesLook;

  /// Asks before a group file is deleted for everyone.
  ///
  /// In zh, this message translates to:
  /// **'删除“{name}”？'**
  String communitiesFilesDeleteTitle(String name);

  /// Explains communitiesFilesDeleteTitle.
  ///
  /// In zh, this message translates to:
  /// **'官方 App 会把它从大家的群文件里去掉，服务器上的文件也会删除。已经另存的人仍然有。'**
  String get communitiesFilesDeleteText;

  /// Shown for a moment after a group file was deleted.
  ///
  /// In zh, this message translates to:
  /// **'已经删除'**
  String get communitiesFilesDeleted;

  /// Below a group file of the user that they wanted to delete: the server refused. The reason is a whole sentence of its own.
  ///
  /// In zh, this message translates to:
  /// **'没有删掉，大家还看得到。{reason}'**
  String communitiesFilesNotDeleted(String reason);

  /// What the user can do with such a file. It does not ask again whether they are sure.
  ///
  /// In zh, this message translates to:
  /// **'再删除一次'**
  String get communitiesFilesDeleteAgain;

  /// Shown for a moment when the user chooses something from the menu of a group file that was deleted while the menu was open.
  ///
  /// In zh, this message translates to:
  /// **'这个文件已经被删除了'**
  String get communitiesFilesGoneMeanwhile;

  /// How much of the space for the files of a community is taken.
  ///
  /// In zh, this message translates to:
  /// **'已用 {used}，共 {limit}'**
  String communitiesFilesSpace(String used, String limit);

  /// Title of the explanation of communitiesFilesSpace.
  ///
  /// In zh, this message translates to:
  /// **'文件空间'**
  String get communitiesFilesSpaceTitle;

  /// Explains communitiesFilesSpace. The server is that of the user’s account.
  ///
  /// In zh, this message translates to:
  /// **'账号在 {server} 的成员，在这个社群里上传的文件一共可以占 {limit}。群公告里的文件，还有聊天频道里没有到期的图片、语音和文件，也算在内。账号在别的服务器的成员，用的是他们自己服务器上的空间。'**
  String communitiesFilesSpaceText(String server, String limit);

  /// In place of communitiesFilesUpload.
  ///
  /// In zh, this message translates to:
  /// **'文件空间用完了，现在不能上传。群主或管理员删掉一些群文件以后，就可以再上传。'**
  String get communitiesFilesFull;

  /// As communitiesFilesFull, for the owner and the admins, who can delete all group files.
  ///
  /// In zh, this message translates to:
  /// **'文件空间用完了，现在谁也不能上传。删掉一些群文件以后，就可以再上传。'**
  String get communitiesFilesFullAdmin;

  /// Button for the owner and the admins, below communitiesFilesFullAdmin.
  ///
  /// In zh, this message translates to:
  /// **'查看每名成员占用的空间'**
  String get communitiesFilesUsage;

  /// In place of communitiesFilesUpload.
  ///
  /// In zh, this message translates to:
  /// **'只有群主和管理员可以上传群文件'**
  String get communitiesFilesAdminsOnly;

  /// In place of communitiesFilesUpload.
  ///
  /// In zh, this message translates to:
  /// **'已经全员禁言，只有群主和管理员可以上传'**
  String get communitiesFilesMutedAll;

  /// In place of communitiesFilesUpload, while the operator of the server is closing the community.
  ///
  /// In zh, this message translates to:
  /// **'社群正在关闭，不能再上传群文件'**
  String get communitiesFilesClosing;

  /// In place of communitiesFilesUpload.
  ///
  /// In zh, this message translates to:
  /// **'你被禁言了，{time} 之后可以上传'**
  String communitiesFilesMuted(String time);

  /// Title of the page with the pinned announcements of a community, and the words above the first of them in the channel.
  ///
  /// In zh, this message translates to:
  /// **'置顶公告'**
  String get communitiesPinned;

  /// As communitiesPinned in the channel, when there are several.
  ///
  /// In zh, this message translates to:
  /// **'置顶公告（{count} 条）'**
  String communitiesPinnedCount(int count);

  /// On the page communitiesPinned, after the last one was unpinned.
  ///
  /// In zh, this message translates to:
  /// **'没有置顶的公告'**
  String get communitiesPinnedNone;

  /// In the menu of an announcement: keeps it at the top of the channel for everyone.
  ///
  /// In zh, this message translates to:
  /// **'置顶'**
  String get communitiesPin;

  /// In the menu of a pinned announcement, and on the page communitiesPinned.
  ///
  /// In zh, this message translates to:
  /// **'取消置顶'**
  String get communitiesUnpin;

  /// On the page communitiesPinned: goes to the announcement among the others.
  ///
  /// In zh, this message translates to:
  /// **'在群公告里查看'**
  String get communitiesPinnedShow;

  /// Why an announcement was not pinned.
  ///
  /// In zh, this message translates to:
  /// **'最多置顶 {max} 条公告。先取消一条，再置顶这一条。'**
  String communitiesErrorTooManyPinned(int max);

  /// Hint in the search field above the member list.
  ///
  /// In zh, this message translates to:
  /// **'按昵称找'**
  String get communitiesFindMember;

  /// As communitiesFindMember, for the owner and the admins, whose list has the account IDs.
  ///
  /// In zh, this message translates to:
  /// **'按昵称或账号 ID 找'**
  String get communitiesFindMemberOrId;

  /// What screen readers say for the button that empties the search field above the member list.
  ///
  /// In zh, this message translates to:
  /// **'清空'**
  String get communitiesFindClear;

  /// Heading in the member list.
  ///
  /// In zh, this message translates to:
  /// **'群主和管理员（{count}）'**
  String communitiesTeamCount(int count);

  /// Heading in the member list.
  ///
  /// In zh, this message translates to:
  /// **'成员（{count}）'**
  String communitiesOthersCount(int count);

  /// Heading in the member list.
  ///
  /// In zh, this message translates to:
  /// **'已经邀请，还没有加入（{count}）'**
  String communitiesInvitedCount(int count);

  /// Below communitiesInvitedCount, in encrypted communities.
  ///
  /// In zh, this message translates to:
  /// **'从邀请的时候起，频道里的新消息也加密给了他们，他们加入以后看得到。'**
  String get communitiesInvitedKeys;

  /// In place of the member list when nobody fits what the user looks for.
  ///
  /// In zh, this message translates to:
  /// **'没有找到'**
  String get communitiesNobodyFound;

  /// Title of the page where the user chooses whom a message mentions.
  ///
  /// In zh, this message translates to:
  /// **'选择提醒的人'**
  String get communitiesMention;

  /// First row of the page where the user chooses whom a message mentions.
  ///
  /// In zh, this message translates to:
  /// **'所有人'**
  String get communitiesMentionEveryone;

  /// In place of the members on the page where the user chooses whom a message mentions.
  ///
  /// In zh, this message translates to:
  /// **'社群里还没有别的成员'**
  String get communitiesMentionNobody;

  /// Beside the own name in the member list.
  ///
  /// In zh, this message translates to:
  /// **'我'**
  String get communitiesMe;

  /// In a line about a member who is muted.
  ///
  /// In zh, this message translates to:
  /// **'禁言到 {time}'**
  String communitiesMutedUntil(String time);

  /// Title of the page about a member of a community.
  ///
  /// In zh, this message translates to:
  /// **'成员资料'**
  String get communitiesMember;

  /// In place of the page about somebody who was in the community.
  ///
  /// In zh, this message translates to:
  /// **'已经不在这个社群里'**
  String get communitiesMemberGone;

  /// On the page about somebody who was invited to a community and has not joined.
  ///
  /// In zh, this message translates to:
  /// **'还没有接受邀请'**
  String get communitiesMemberInvited;

  /// Explains communitiesMemberInvited.
  ///
  /// In zh, this message translates to:
  /// **'加入社群以后，才能从这里发起私聊。'**
  String get communitiesMemberInvitedText;

  /// Row on the page about a member, for the owner and the admins.
  ///
  /// In zh, this message translates to:
  /// **'账号 ID'**
  String get communitiesAccountId;

  /// Explains communitiesAccountId.
  ///
  /// In zh, this message translates to:
  /// **'只有群主和管理员的 App 里显示。'**
  String get communitiesAccountIdText;

  /// Button on the page about a member.
  ///
  /// In zh, this message translates to:
  /// **'发起私聊'**
  String get communitiesStartChat;

  /// Row on the page about a community.
  ///
  /// In zh, this message translates to:
  /// **'我在本群的昵称'**
  String get communitiesNickname;

  /// Value of communitiesNickname.
  ///
  /// In zh, this message translates to:
  /// **'没有设置'**
  String get communitiesNicknameNone;

  /// Heading of the page for the nickname in a community.
  ///
  /// In zh, this message translates to:
  /// **'在这个社群里怎样称呼你？'**
  String get communitiesNicknameHeading;

  /// Explains communitiesNicknameHeading.
  ///
  /// In zh, this message translates to:
  /// **'只用在“{name}”里。不填时，大家看到的是你账号的名字。'**
  String communitiesNicknameText(String name);

  /// Label of the field for the nickname.
  ///
  /// In zh, this message translates to:
  /// **'昵称'**
  String get communitiesNicknameField;

  /// Title of a hint on the page for the nickname.
  ///
  /// In zh, this message translates to:
  /// **'换了昵称，账号还是同一个'**
  String get communitiesNicknameNote;

  /// Explains communitiesNicknameNote.
  ///
  /// In zh, this message translates to:
  /// **'群主和管理员看得到你的账号 ID，别的成员用技术手段也查得到，还能用它查到你账号的名字和头像。要彻底分开，得另外注册一个账号。'**
  String get communitiesNicknameNoteText;

  /// Button that saves the nickname.
  ///
  /// In zh, this message translates to:
  /// **'保存'**
  String get communitiesSave;

  /// Shown for a moment after the nickname was saved.
  ///
  /// In zh, this message translates to:
  /// **'昵称改好了，各个频道过几秒跟着变'**
  String get communitiesNicknameSaved;

  /// Button below the picture of a community, or of the user in one, where there is none yet: lets them choose one of their pictures.
  ///
  /// In zh, this message translates to:
  /// **'设置头像'**
  String get communitiesPictureSet;

  /// The same button where there is a picture: asks what to do with it.
  ///
  /// In zh, this message translates to:
  /// **'换头像'**
  String get communitiesPictureChange;

  /// In what communitiesPictureChange asks.
  ///
  /// In zh, this message translates to:
  /// **'换一张'**
  String get communitiesPictureNew;

  /// In what communitiesPictureChange asks. A community shows with the first letter of its name then, the user with the picture of the account.
  ///
  /// In zh, this message translates to:
  /// **'去掉头像'**
  String get communitiesPictureRemove;

  /// The core library cannot read the picture that the user chose.
  ///
  /// In zh, this message translates to:
  /// **'这张图片用不了，换一张试试。'**
  String get communitiesPictureUnsupported;

  /// Row on the profile of a community, and the page that it opens: the picture that the user has in this community alone. Below communitiesNickname.
  ///
  /// In zh, this message translates to:
  /// **'我在本群的头像'**
  String get communitiesOwnPicture;

  /// Screen readers say this in communitiesOwnPicture where others see the picture.
  ///
  /// In zh, this message translates to:
  /// **'已经设置'**
  String get communitiesOwnPictureThere;

  /// Below the picture on the page communitiesOwnPicture, where the user has one in this community alone.
  ///
  /// In zh, this message translates to:
  /// **'只用在“{name}”里，别处还是你账号的头像。头像不加密，服务器也看得到。'**
  String communitiesOwnPictureText(String name);

  /// The same where the user has none in this community alone.
  ///
  /// In zh, this message translates to:
  /// **'大家看到的是你账号的头像。可以另选一张，只用在“{name}”里。头像不加密，服务器也看得到。'**
  String communitiesOwnPictureNoneText(String name);

  /// Title of the notice on the page communitiesOwnPicture. Its text is communitiesNicknameNoteText.
  ///
  /// In zh, this message translates to:
  /// **'换了头像，账号还是同一个'**
  String get communitiesOwnPictureNote;

  /// Shows for a moment once the user has another picture in a community.
  ///
  /// In zh, this message translates to:
  /// **'头像换好了，各个频道过几秒跟着变'**
  String get communitiesOwnPictureChanged;

  /// Shows for a moment once the user has no picture of their own in a community any more.
  ///
  /// In zh, this message translates to:
  /// **'头像去掉了，各个频道过几秒跟着变'**
  String get communitiesOwnPictureRemoved;

  /// Error when a community is looked up or joined.
  ///
  /// In zh, this message translates to:
  /// **'找不到这个社群。链接可能不完整，也可能它已经不在了。'**
  String get communitiesErrorNotFound;

  /// Error when a community is looked up or joined.
  ///
  /// In zh, this message translates to:
  /// **'这个社群已经解散了。'**
  String get communitiesErrorDissolved;

  /// Error when a community is looked up or joined.
  ///
  /// In zh, this message translates to:
  /// **'社群所在的服务器连不上，过一会儿再试。'**
  String get communitiesErrorUnreachable;

  /// Error when a community is looked up or joined: the operator blocked its server, or it is not one of those the user's server connects to.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器不和社群所在的服务器来往，所以看不到，也加入不了。'**
  String get communitiesErrorServerBlocked;

  /// Error when a community is looked up or joined.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器屏蔽了这个社群，所以看不到，也加入不了。'**
  String get communitiesErrorBlocked;

  /// Error when the user joins or applies to a community.
  ///
  /// In zh, this message translates to:
  /// **'现在不能这样做。社群的加入方式可能改了，也可能你被拉黑了。'**
  String get communitiesErrorForbidden;

  /// Error when somebody whom the community banned tries to join or applies again, in place of communitiesErrorForbidden.
  ///
  /// In zh, this message translates to:
  /// **'还是不能加入。多半还没有解除拉黑，也可能社群的加入方式改了。'**
  String get communitiesErrorStillBanned;

  /// Error when a member does something in a community.
  ///
  /// In zh, this message translates to:
  /// **'现在不能这样做。你可能已经不在这个社群里，也可能权限变了。'**
  String get communitiesErrorNotAllowed;

  /// Why an own message in a channel was not sent again by itself: the user decides that.
  ///
  /// In zh, this message translates to:
  /// **'上次发送没有收到服务器的答复，消息可能已经在频道里了。再发一次，别人可能会看到两条。'**
  String get communitiesErrorMayBeSent;

  /// Why the user cannot join a community, or why their joining was undone.
  ///
  /// In zh, this message translates to:
  /// **'社群满员了，要等有人退出才能加入。'**
  String get communitiesLimitMembers;

  /// As communitiesLimitMembers, when the server says how many members there can be.
  ///
  /// In zh, this message translates to:
  /// **'社群满员了，最多 {max} 人，要等有人退出才能加入。'**
  String communitiesLimitMembersMax(int max);

  /// Why the user cannot join or create a community, or why their joining was undone.
  ///
  /// In zh, this message translates to:
  /// **'你的账号加入的社群已经到了服务器的上限。先退出一个再试。'**
  String get communitiesLimitJoined;

  /// As communitiesLimitJoined, when the server says how many communities one account can be in.
  ///
  /// In zh, this message translates to:
  /// **'你的账号最多同时加入 {max} 个社群，已经到了上限。先退出一个再试。'**
  String communitiesLimitJoinedMax(int max);

  /// Why the user cannot create a community.
  ///
  /// In zh, this message translates to:
  /// **'你的账号建立的社群已经到了服务器的上限。'**
  String get communitiesLimitOwned;

  /// As communitiesLimitOwned, when the server says how many communities one account can own.
  ///
  /// In zh, this message translates to:
  /// **'你的账号最多建立 {max} 个社群，已经到了上限。'**
  String communitiesLimitOwnedMax(int max);

  /// Error when the app does not know which limit of the server is reached.
  ///
  /// In zh, this message translates to:
  /// **'到了服务器的上限，现在不行。'**
  String get communitiesLimitUnknown;
}

class _CommunitiesLocalizationsDelegate
    extends LocalizationsDelegate<CommunitiesLocalizations> {
  const _CommunitiesLocalizationsDelegate();

  @override
  Future<CommunitiesLocalizations> load(Locale locale) {
    return SynchronousFuture<CommunitiesLocalizations>(
      lookupCommunitiesLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_CommunitiesLocalizationsDelegate old) => false;
}

CommunitiesLocalizations lookupCommunitiesLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return CommunitiesLocalizationsEn();
    case 'zh':
      return CommunitiesLocalizationsZh();
  }

  throw FlutterError(
    'CommunitiesLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
