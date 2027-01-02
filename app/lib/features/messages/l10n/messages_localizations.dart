// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'messages_localizations_en.dart';
import 'messages_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of MessagesLocalizations
/// returned by `MessagesLocalizations.of(context)`.
///
/// Applications need to include `MessagesLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/messages_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: MessagesLocalizations.localizationsDelegates,
///   supportedLocales: MessagesLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the MessagesLocalizations.supportedLocales
/// property.
abstract class MessagesLocalizations {
  MessagesLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static MessagesLocalizations of(BuildContext context) {
    return Localizations.of<MessagesLocalizations>(
      context,
      MessagesLocalizations,
    )!;
  }

  static const LocalizationsDelegate<MessagesLocalizations> delegate =
      _MessagesLocalizationsDelegate();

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

  /// Label of the Messages tab in the bottom navigation bar.
  ///
  /// In zh, this message translates to:
  /// **'消息'**
  String get messagesTab;

  /// Title of the Messages page.
  ///
  /// In zh, this message translates to:
  /// **'消息'**
  String get messagesTitle;

  /// Shown on the Messages page while there are no private chats.
  ///
  /// In zh, this message translates to:
  /// **'还没有私聊'**
  String get messagesEmpty;

  /// Below messagesEmpty: how to start a private chat.
  ///
  /// In zh, this message translates to:
  /// **'用对方的链接或账号 ID 发起私聊，也可以从社群的成员列表里发起。'**
  String get messagesEmptyHint;

  /// Button that opens the page for starting a private chat, and the title of that page.
  ///
  /// In zh, this message translates to:
  /// **'发起私聊'**
  String get messagesStart;

  /// A line at the top of a page while the account can be read but not used, for example after a login on another phone.
  ///
  /// In zh, this message translates to:
  /// **'这台手机现在只能查看，不能发送。'**
  String get messagesReadOnly;

  /// Stands for the name of somebody whose name and account ID the app does not know.
  ///
  /// In zh, this message translates to:
  /// **'没有名字的账号'**
  String get messagesNameless;

  /// Stands for the name of the other person in a private chat that came back from the server with more than one other account, until the user has chosen which of them it is.
  ///
  /// In zh, this message translates to:
  /// **'还没有选定对方'**
  String get messagesUnchosen;

  /// What screen readers say for the sign of a chat whose notifications are off.
  ///
  /// In zh, this message translates to:
  /// **'免打扰'**
  String get messagesMuted;

  /// What screen readers say for the number of unread messages of a chat, and at the Messages tab for how much waits there.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条未读'**
  String messagesUnread(int count);

  /// The latest message of a chat, sent by the user.
  ///
  /// In zh, this message translates to:
  /// **'我：{text}'**
  String messagesOwn(String text);

  /// State of a private chat in the list: the user's request has no answer yet.
  ///
  /// In zh, this message translates to:
  /// **'请求已发出，等对方接受'**
  String get messagesRequested;

  /// State of a private chat in the list: the peer declined the request.
  ///
  /// In zh, this message translates to:
  /// **'对方没有接受请求'**
  String get messagesDeclined;

  /// State of a private chat in the list: the peer left it. A tag.
  ///
  /// In zh, this message translates to:
  /// **'对方已退出'**
  String get messagesPeerLeft;

  /// State of a private chat in the list: the user's server ended it. A tag.
  ///
  /// In zh, this message translates to:
  /// **'已结束'**
  String get messagesEnded;

  /// State of a private chat in the list: the request can no longer reach the peer, as the operator of the user's server blocked the server of the peer.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器不再和对方的服务器来往'**
  String get messagesServerBlocked;

  /// State of a private chat in the list: the user blocked the peer. A tag.
  ///
  /// In zh, this message translates to:
  /// **'已拉黑'**
  String get messagesBlocked;

  /// Short alert of a private chat: its room has a third account.
  ///
  /// In zh, this message translates to:
  /// **'多出了一个别的账号'**
  String get messagesExtraAccount;

  /// Alert above the messages of a private chat: its room has a third account.
  ///
  /// In zh, this message translates to:
  /// **'服务器把别的账号加进了这段私聊：{account}。它读不到你们的消息。'**
  String messagesExtraAccountNamed(String account);

  /// Explains messagesExtraAccount on the page of the chat.
  ///
  /// In zh, this message translates to:
  /// **'只有服务器能把别的账号加进来。它读不到你们的消息，它发的内容也不会显示。你们可以照常聊天。'**
  String get messagesExtraAccountText;

  /// Short alert of a private chat: the peer's encryption identity is not the one that this phone remembers. It changed, or the user scanned another one on the peer's phone.
  ///
  /// In zh, this message translates to:
  /// **'对方的身份对不上，确认之前不能发送'**
  String get messagesIdentityChanged;

  /// Explains messagesIdentityChanged on the page of the chat.
  ///
  /// In zh, this message translates to:
  /// **'服务器给出的身份，和这台手机记着的不是同一个。对方可能换了手机，或者重置了加密，也可能有人在冒充。最好先当面或者打电话问一问，不要在这个聊天里问。确认之前，什么都不会发给对方。'**
  String get messagesIdentityChangedText;

  /// Short alert of a private chat: the peer is changing its identity key right now.
  ///
  /// In zh, this message translates to:
  /// **'对方正在更换密钥，消息会晚一点发出'**
  String get messagesIdentityUpdating;

  /// Explains messagesIdentityUpdating on the page of the chat.
  ///
  /// In zh, this message translates to:
  /// **'对方正在更换身份密钥，一般几秒钟就好。这期间你发的消息先留在手机上，好了会自己发出，不用你做什么。'**
  String get messagesIdentityUpdatingText;

  /// Short alert of a private chat: the peer's identity fails its check.
  ///
  /// In zh, this message translates to:
  /// **'对方的身份没有通过核对，不能发送'**
  String get messagesIdentityRefused;

  /// Explains messagesIdentityRefused on the page of the chat.
  ///
  /// In zh, this message translates to:
  /// **'可能有人在冒充对方，比如用对方已经换掉的密钥；也可能是这个 App 太旧，看不懂对方的身份证明。弄清楚之前，什么都不会发给对方。'**
  String get messagesIdentityRefusedText;

  /// Short alert of a private chat restored from the server: the phone does not know which account is the peer.
  ///
  /// In zh, this message translates to:
  /// **'需要确认对方，确认之前不能发送'**
  String get messagesPeerChoice;

  /// Explains messagesPeerChoice on the page of the chat.
  ///
  /// In zh, this message translates to:
  /// **'这段私聊是从服务器恢复的，里面不止一个别的账号，手机分不出哪个是对方。你选定之前，什么都不会发出去。'**
  String get messagesPeerChoiceText;

  /// Short alert of a private chat restored from the server: the user has not confirmed the peer on this phone.
  ///
  /// In zh, this message translates to:
  /// **'对方没有经过本机确认，不能发送'**
  String get messagesPeerUnconfirmed;

  /// Explains messagesPeerUnconfirmed on the page of the chat.
  ///
  /// In zh, this message translates to:
  /// **'这段私聊是从服务器恢复的，对方是谁，手机只能听服务器的。最好当面扫对方手机上的二维码核对，也可以自己确认。在这之前，什么都不会发出去。'**
  String get messagesPeerUnconfirmedText;

  /// Row above the private chats that opens what waits for the user, and the title of that page.
  ///
  /// In zh, this message translates to:
  /// **'通知'**
  String get messagesNotices;

  /// What screen readers say for the number of notices.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条通知'**
  String messagesNoticeCount(int count);

  /// Shown on the page of notices when there are none.
  ///
  /// In zh, this message translates to:
  /// **'没有通知'**
  String get messagesNoNotices;

  /// Below messagesNoNotices.
  ///
  /// In zh, this message translates to:
  /// **'私聊请求、入群申请、举报、举报的结果和身份变化会出现在这里。'**
  String get messagesNoNoticesHint;

  /// Kind of notice: somebody asks for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'私聊请求'**
  String get messagesNoticeRequest;

  /// Kind of notice: somebody applied to join a community that the user manages.
  ///
  /// In zh, this message translates to:
  /// **'入群申请'**
  String get messagesNoticeApplication;

  /// Kind of notice: a member of a community that the user manages reported something.
  ///
  /// In zh, this message translates to:
  /// **'新的举报'**
  String get messagesNoticeReport;

  /// Kind of notice: for a week no phone of the owner or an admin of a community has confirmed that it has the user's report.
  ///
  /// In zh, this message translates to:
  /// **'举报没有回音'**
  String get messagesNoticeReportUnanswered;

  /// Kind of notice: the encryption identity of a contact changed.
  ///
  /// In zh, this message translates to:
  /// **'对方的身份对不上'**
  String get messagesNoticeIdentity;

  /// Kind of notice: the operator of the user's server has decided about something that the user reported to them, maybe that nothing was wrong. It opens the page of reportsOperators, which has the outcome
  ///
  /// In zh, this message translates to:
  /// **'运营者处理了你的举报'**
  String get messagesNoticeReportDecided;

  /// A notice on one line: what kind it is, then the person or community it is about. Also a person and the note of their request for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'{what}：{whom}'**
  String messagesNoticeAbout(String what, String whom);

  /// Title of the page of an incoming request for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'私聊请求'**
  String get messagesRequestTitle;

  /// Where the two found each other, on the page of a request.
  ///
  /// In zh, this message translates to:
  /// **'来自社群“{name}”的成员列表'**
  String messagesRequestSource(String name);

  /// As messagesRequestSource, when the app does not know the community's name.
  ///
  /// In zh, this message translates to:
  /// **'来自一个社群的成员列表'**
  String get messagesRequestSourceUnknown;

  /// Heading above the text that came with a request.
  ///
  /// In zh, this message translates to:
  /// **'附言'**
  String get messagesNote;

  /// Stands for the note of a request without one.
  ///
  /// In zh, this message translates to:
  /// **'对方没有写附言。'**
  String get messagesNoNote;

  /// Title of the hint on the page of an incoming request, while the switch below it is off.
  ///
  /// In zh, this message translates to:
  /// **'接受以后，对方可能看到你的 IP 地址'**
  String get messagesIpTitle;

  /// Explains messagesIpTitle.
  ///
  /// In zh, this message translates to:
  /// **'两台手机直接相连时，双方看得到彼此的 IP 地址。'**
  String get messagesIpText;

  /// Title of the hint on the page of an incoming request, while the switch below it is on.
  ///
  /// In zh, this message translates to:
  /// **'对方看不到你的 IP 地址'**
  String get messagesIpHiddenTitle;

  /// Explains messagesIpHiddenTitle.
  ///
  /// In zh, this message translates to:
  /// **'你们的消息改经中继转发，中继不保存消息。'**
  String get messagesIpHiddenText;

  /// Switch on the page of an incoming request.
  ///
  /// In zh, this message translates to:
  /// **'对这个人隐藏 IP'**
  String get messagesHideIpForPeer;

  /// Below messagesHideIpForPeer.
  ///
  /// In zh, this message translates to:
  /// **'以后可以在私聊信息里改。'**
  String get messagesHideIpForPeerText;

  /// Why the switch for hiding the IP address is off.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器没有中继，不能隐藏 IP。'**
  String get messagesNoRelay;

  /// Button that accepts a request for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'接受'**
  String get messagesAccept;

  /// Button that declines a request for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'拒绝'**
  String get messagesDecline;

  /// Shown for a moment after the user declined a request.
  ///
  /// In zh, this message translates to:
  /// **'已拒绝'**
  String get messagesDeclinedToast;

  /// Shown on the page of a request that is not there any more.
  ///
  /// In zh, this message translates to:
  /// **'这个请求已经不在了'**
  String get messagesRequestGone;

  /// Below messagesRequestGone.
  ///
  /// In zh, this message translates to:
  /// **'对方可能撤回了请求。'**
  String get messagesRequestGoneText;

  /// Label of the field on the page for starting a private chat.
  ///
  /// In zh, this message translates to:
  /// **'对方的链接或账号 ID'**
  String get messagesStartField;

  /// Explains messagesStartField.
  ///
  /// In zh, this message translates to:
  /// **'对方可以在“我的”页里复制自己的链接。账号 ID 的样子是 @名字:服务器。'**
  String get messagesStartHelper;

  /// Button that puts the text of the clipboard into the field.
  ///
  /// In zh, this message translates to:
  /// **'粘贴'**
  String get messagesStartPaste;

  /// Error: what the user typed is neither a user link nor an account ID.
  ///
  /// In zh, this message translates to:
  /// **'认不出这个链接或账号 ID，请核对一遍。'**
  String get messagesStartUnknown;

  /// Error: what the user entered looks like a link of this app but is broken.
  ///
  /// In zh, this message translates to:
  /// **'这个链接不完整或者有错，请对方重新复制一次。'**
  String get messagesStartMalformed;

  /// Error: the user gave their own link or account ID.
  ///
  /// In zh, this message translates to:
  /// **'这是你自己的账号。'**
  String get messagesStartSelf;

  /// Title of the page on which the user writes a request for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'发送私聊请求'**
  String get messagesComposeTitle;

  /// At the top of the page of a new request.
  ///
  /// In zh, this message translates to:
  /// **'对方接受以后，你们才能互相发消息。'**
  String get messagesComposeText;

  /// Label of the field for the note of a request.
  ///
  /// In zh, this message translates to:
  /// **'附言，可以不写'**
  String get messagesNoteField;

  /// Explains messagesNoteField.
  ///
  /// In zh, this message translates to:
  /// **'只能写文字，不能带文件，链接也点不开。附言会加密，经服务器转交。'**
  String get messagesNoteHelper;

  /// Error: the note of a request is too long.
  ///
  /// In zh, this message translates to:
  /// **'最多 {max} 个字，现在多了 {over} 个。'**
  String messagesNoteTooLong(int max, int over);

  /// Button that sends a request for a private chat.
  ///
  /// In zh, this message translates to:
  /// **'发送请求'**
  String get messagesSendRequest;

  /// Title of the note above a button with which the user turns to other people, while their own account has no name.
  ///
  /// In zh, this message translates to:
  /// **'你还没有名字'**
  String get messagesOwnNameless;

  /// Above the button that sends a request for a private chat, for a user whose account has no name.
  ///
  /// In zh, this message translates to:
  /// **'对方只看得到你的账号 ID，认不出是谁。可以先起一个名字。'**
  String get messagesOwnNamelessText;

  /// Button that opens the page on which the user gives their account a name.
  ///
  /// In zh, this message translates to:
  /// **'起一个名字'**
  String get messagesOwnNameChoose;

  /// Shown for a moment when the user started a chat with somebody they already have one with.
  ///
  /// In zh, this message translates to:
  /// **'你们已经有一段私聊，没有再发请求。'**
  String get messagesAlreadyChatting;

  /// Title of the question before a note is sent while “never through the server” is on.
  ///
  /// In zh, this message translates to:
  /// **'附言要经服务器转交'**
  String get messagesNoteServerTitle;

  /// Explains messagesNoteServerTitle.
  ///
  /// In zh, this message translates to:
  /// **'你开着“绝不使用服务器”，可是附言要在对方接受之前送到，只能加密后经服务器转交。服务器看不到内容。不想这样，就去掉附言，只发请求。'**
  String get messagesNoteServerText;

  /// Button that confirms messagesNoteServerTitle.
  ///
  /// In zh, this message translates to:
  /// **'带附言发送'**
  String get messagesNoteServerConfirm;

  /// Error: a private chat with somebody whom the user blocked.
  ///
  /// In zh, this message translates to:
  /// **'你拉黑了对方，先取消拉黑才能私聊。'**
  String get messagesErrorBlocked;

  /// Error: the operator of the user's server has blocked the server of the other person, or the two are not connected.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器不和对方的服务器来往，所以不能和对方私聊。'**
  String get messagesErrorServerBlocked;

  /// Error of accepting a request: somebody has put a third account into the room of the chat, and the server of the user keeps them out of such rooms.
  ///
  /// In zh, this message translates to:
  /// **'这段私聊里不只你们两个账号，你的服务器不让你加入。可以请对方重新发一次请求。'**
  String get messagesErrorThirdAccount;

  /// Error: the peer does not exist or cannot be written to yet; the two look the same.
  ///
  /// In zh, this message translates to:
  /// **'找不到这个账号，或者对方还没有设好加密。请核对账号 ID，或者请对方打开一次 App。'**
  String get messagesErrorUnavailable;

  /// Error: the user has to confirm the other person first. Their identity is not the one that the user last accepted or scanned, or the chat with them came back from the server without what the phone knew. The page of that chat says which, and leads to where the user can confirm.
  ///
  /// In zh, this message translates to:
  /// **'要先确认对方是本人：对方的身份对不上，或者你们的私聊是从服务器恢复的。请打开和对方的私聊确认。什么都没有发出去。'**
  String get messagesErrorUnconfirmed;

  /// Error: the peer is changing its identity key right now. The placeholder is one of the commonWait texts.
  ///
  /// In zh, this message translates to:
  /// **'对方正在更换身份密钥，一般几秒钟就好。请 {wait}后再试。'**
  String messagesErrorIdentityUpdating(String wait);

  /// Error: the peer's identity fails its check, or its server shows no proof for its key.
  ///
  /// In zh, this message translates to:
  /// **'没有核对出对方的身份：服务器拿不出证明，或者有人在冒充。对方删除了账号，也会这样。请当面扫对方手机上的二维码，核对之后才能私聊。'**
  String get messagesErrorIdentityRefused;

  /// Error: too many requests for private chats today. The placeholder is one of the commonWait texts.
  ///
  /// In zh, this message translates to:
  /// **'今天发出的私聊请求已经到了上限，请 {wait}后再试。'**
  String messagesErrorRequestLimit(String wait);

  /// Error of conversationNudge: too many reminders to the same person within an hour. The placeholder is one of the commonWait texts.
  ///
  /// In zh, this message translates to:
  /// **'暂时不能再叫对方了，请 {wait}后再试。对方一打开 App，消息就自动发出。'**
  String messagesErrorNudgeLimit(String wait);

  /// Error: the chat is no longer in the state that the action needs.
  ///
  /// In zh, this message translates to:
  /// **'这段私聊刚刚有了变化，请返回再看一眼。'**
  String get messagesErrorState;

  /// Error: the chat was deleted or withdrawn.
  ///
  /// In zh, this message translates to:
  /// **'这段私聊已经不在了。'**
  String get messagesErrorGone;

  /// Button on the page of a chat, and the title of the page that it opens.
  ///
  /// In zh, this message translates to:
  /// **'私聊信息'**
  String get messagesInfo;

  /// Shown on the page of a chat that is not there any more.
  ///
  /// In zh, this message translates to:
  /// **'这段私聊已经删除'**
  String get messagesGone;

  /// At the bottom of the page of a chat whose request has no answer yet.
  ///
  /// In zh, this message translates to:
  /// **'请求已发出。对方接受以后，你们才能互相发消息。'**
  String get messagesRequestedPanel;

  /// At the bottom of the page of a chat whose request was declined.
  ///
  /// In zh, this message translates to:
  /// **'对方没有接受请求。'**
  String get messagesDeclinedPanel;

  /// At the bottom of the page of a chat that the peer left.
  ///
  /// In zh, this message translates to:
  /// **'对方退出了这段私聊，你发的消息对方收不到。记录还在这台手机上。'**
  String get messagesPeerLeftPanel;

  /// At the bottom of the page of a chat that the user's server ended.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器不再和对方的服务器来往，这段私聊结束了。记录还在这台手机上。'**
  String get messagesServerBlockedPanel;

  /// At the bottom of the page of a chat whose request the user's server ended before the peer answered.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器不再和对方的服务器来往，这个请求作废了。'**
  String get messagesRequestVoidPanel;

  /// At the bottom of the page of a chat whose peer the user blocked.
  ///
  /// In zh, this message translates to:
  /// **'你拉黑了对方，收不到对方的消息，也不能发送。'**
  String get messagesBlockedPanel;

  /// Button for a chat whose request was declined or whose peer left.
  ///
  /// In zh, this message translates to:
  /// **'再发一次请求'**
  String get messagesRequestAgain;

  /// Row with the account ID of the peer, which a tap copies.
  ///
  /// In zh, this message translates to:
  /// **'账号 ID'**
  String get messagesAccountId;

  /// Switch that turns the notifications of a chat off.
  ///
  /// In zh, this message translates to:
  /// **'免打扰'**
  String get messagesMute;

  /// Explains messagesMute.
  ///
  /// In zh, this message translates to:
  /// **'有新消息时不提醒，未读数照常显示。'**
  String get messagesMuteText;

  /// Heading above the delivery settings of a chat.
  ///
  /// In zh, this message translates to:
  /// **'消息怎么送达'**
  String get messagesDelivery;

  /// Setting of a private chat.
  ///
  /// In zh, this message translates to:
  /// **'绝不使用服务器'**
  String get messagesNeverServer;

  /// Explains messagesNeverServer: exactly what does and what does not go through servers.
  ///
  /// In zh, this message translates to:
  /// **'消息不在任何服务器上保存；对方不在线时，每条消息都先问你。登录、建立连接和“叫对方上线”的提醒仍然经过服务器；直连打不通或者开了“隐藏 IP”时，消息经不保存内容的中继转发。'**
  String get messagesNeverServerText;

  /// Setting of a private chat.
  ///
  /// In zh, this message translates to:
  /// **'隐藏 IP'**
  String get messagesHideIp;

  /// Explains messagesHideIp.
  ///
  /// In zh, this message translates to:
  /// **'消息改经中继转发，对方看不到你的 IP 地址。中继只转发，不保存。'**
  String get messagesHideIpText;

  /// Warning: hiding the IP address is on while the server has no relay.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器现在没有中继，所以和对方建立不了连接。消息会经服务器送达，开着“绝不使用服务器”时就留在手机上等。'**
  String get messagesHideIpStuck;

  /// Value of a setting of a chat that follows the default for all chats, which is on.
  ///
  /// In zh, this message translates to:
  /// **'跟随默认：开'**
  String get messagesFollowsOn;

  /// Value of a setting of a chat that follows the default for all chats, which is off.
  ///
  /// In zh, this message translates to:
  /// **'跟随默认：关'**
  String get messagesFollowsOff;

  /// Value of a setting of a chat, and a choice for it.
  ///
  /// In zh, this message translates to:
  /// **'开'**
  String get messagesOn;

  /// Value of a setting of a chat, and a choice for it.
  ///
  /// In zh, this message translates to:
  /// **'关'**
  String get messagesOff;

  /// Choice for a setting of a chat: the default for all chats applies.
  ///
  /// In zh, this message translates to:
  /// **'跟随默认设置'**
  String get messagesFollow;

  /// Explains messagesFollow.
  ///
  /// In zh, this message translates to:
  /// **'在“我的”页里改默认设置，这段私聊跟着变。'**
  String get messagesFollowText;

  /// Button that blocks the peer of a chat.
  ///
  /// In zh, this message translates to:
  /// **'拉黑对方'**
  String get messagesBlock;

  /// Title of the question before somebody is blocked.
  ///
  /// In zh, this message translates to:
  /// **'拉黑{name}？'**
  String messagesBlockTitle(String name);

  /// Explains messagesBlockTitle.
  ///
  /// In zh, this message translates to:
  /// **'对方的消息和请求都不再送到你这里。你们都在的社群里，对方发的消息、公告和文件你也看不到。对方不会知道，但是你的服务器的运营者看得到你拉黑了谁。'**
  String get messagesBlockText;

  /// Follows messagesBlockText when the user is the owner or an admin of one community that the other person is in.
  ///
  /// In zh, this message translates to:
  /// **'对方也在你管理的“{name}”里。拉黑以后你看不到对方在那里说了什么，也就管不了。'**
  String messagesBlockManaged(String name);

  /// Follows messagesBlockText like messagesBlockManaged, when there is more than one such community.
  ///
  /// In zh, this message translates to:
  /// **'对方也在你管理的 {count} 个社群里。拉黑以后你看不到对方在那里说了什么，也就管不了。'**
  String messagesBlockManagedMany(int count);

  /// Follows messagesBlockText instead of messagesBlockManaged when the user runs a community and the app does not know whether the other person is in it, such as for an ordinary member of another community, whose account it does not know.
  ///
  /// In zh, this message translates to:
  /// **'要是对方也在你管理的社群里，拉黑以后你看不到对方在那里说了什么，也就管不了。'**
  String get messagesBlockManagedPerhaps;

  /// Follows messagesBlockText in the question before the user blocks somebody whose request for a private chat they have not answered. The way to report is on the same page.
  ///
  /// In zh, this message translates to:
  /// **'要举报的话，先举报再拉黑：拉黑以后，这个请求就不显示了。'**
  String get messagesBlockRequestText;

  /// Button that confirms messagesBlockTitle.
  ///
  /// In zh, this message translates to:
  /// **'拉黑'**
  String get messagesBlockConfirm;

  /// Shown for a moment after somebody was blocked.
  ///
  /// In zh, this message translates to:
  /// **'已拉黑'**
  String get messagesBlockedToast;

  /// Button that unblocks somebody.
  ///
  /// In zh, this message translates to:
  /// **'取消拉黑'**
  String get messagesUnblock;

  /// Shown for a moment after somebody was unblocked.
  ///
  /// In zh, this message translates to:
  /// **'已取消拉黑'**
  String get messagesUnblockedToast;

  /// Button that deletes a chat, and the title of the question before it.
  ///
  /// In zh, this message translates to:
  /// **'删除私聊'**
  String get messagesDelete;

  /// What deleting an active chat does.
  ///
  /// In zh, this message translates to:
  /// **'聊天记录会从这台手机上删掉，找不回来。对方会看到你退出了。'**
  String get messagesDeleteText;

  /// What deleting a chat does that the peer has left already.
  ///
  /// In zh, this message translates to:
  /// **'聊天记录会从这台手机上删掉，找不回来。'**
  String get messagesDeleteLeftText;

  /// What stays on the phone after a chat was deleted; follows one of the other texts about deleting.
  ///
  /// In zh, this message translates to:
  /// **'手机和以后的备份里仍留着对方的账号 ID 和身份密钥，不留消息。这样，以后有人冒充这个账号，手机认得出来。'**
  String get messagesDeleteKept;

  /// Button that confirms deleting a chat.
  ///
  /// In zh, this message translates to:
  /// **'删除'**
  String get messagesDeleteConfirm;

  /// Shown for a moment after a chat was deleted.
  ///
  /// In zh, this message translates to:
  /// **'已删除'**
  String get messagesDeletedToast;

  /// Button that withdraws a request that has no answer yet, and the title of the question before it.
  ///
  /// In zh, this message translates to:
  /// **'撤回请求'**
  String get messagesWithdraw;

  /// What withdrawing a request does.
  ///
  /// In zh, this message translates to:
  /// **'对方不会再看到这个请求，附言也从这台手机上删掉。'**
  String get messagesWithdrawText;

  /// Button that confirms messagesWithdraw.
  ///
  /// In zh, this message translates to:
  /// **'撤回'**
  String get messagesWithdrawConfirm;

  /// Shown for a moment after a request was withdrawn.
  ///
  /// In zh, this message translates to:
  /// **'已撤回请求'**
  String get messagesWithdrawnToast;

  /// Title of the page that says whether the phone can be sure who somebody is, and the row that opens it.
  ///
  /// In zh, this message translates to:
  /// **'对方的身份'**
  String get messagesContact;

  /// Explains messagesContact in the row that opens the page.
  ///
  /// In zh, this message translates to:
  /// **'手机凭什么认出对方，当面怎样核对'**
  String get messagesContactRow;

  /// On the page of messagesContact: the user scanned the QR code on the phone of the contact.
  ///
  /// In zh, this message translates to:
  /// **'当面核对过'**
  String get messagesContactVerified;

  /// Explains messagesContactVerified.
  ///
  /// In zh, this message translates to:
  /// **'你扫过对方手机上的二维码，和服务器给出的身份一致。'**
  String get messagesContactVerifiedText;

  /// Below what the phone knows about the identity of a contact, while nothing is wrong with it.
  ///
  /// In zh, this message translates to:
  /// **'以后这个身份变了，手机会提醒你。'**
  String get messagesContactWatch;

  /// On the page of messagesContact: the identity passed its check, but the user has not verified it in person.
  ///
  /// In zh, this message translates to:
  /// **'没有发现问题'**
  String get messagesContactFine;

  /// Explains messagesContactFine for a regular account.
  ///
  /// In zh, this message translates to:
  /// **'对方是谁，现在只有服务器说了算。见面时扫一下对方手机上的二维码，就能确定服务器说的是真的。'**
  String get messagesContactFineText;

  /// Explains messagesContactFine for a key identity.
  ///
  /// In zh, this message translates to:
  /// **'对方用自己的密钥证明了这个身份。可是手机不知道拿着密钥的是不是你认识的那个人，见面时扫一下对方手机上的二维码就能确定。'**
  String get messagesContactFineKey;

  /// Explains messagesContactFine for an account of another kind of server.
  ///
  /// In zh, this message translates to:
  /// **'这不是 U社 的账号。对方是谁只有它的服务器能说明，手机核对不了。'**
  String get messagesContactFineOther;

  /// On the page of messagesContact: nothing can be encrypted to the contact yet.
  ///
  /// In zh, this message translates to:
  /// **'对方还没有设置好加密'**
  String get messagesContactNotSetUp;

  /// Explains messagesContactNotSetUp.
  ///
  /// In zh, this message translates to:
  /// **'现在什么都发不过去。对方登录以后，App 会自己设好，不用你做什么。'**
  String get messagesContactNotSetUpText;

  /// On the page of messagesContact: a warning.
  ///
  /// In zh, this message translates to:
  /// **'对方的加密身份变了'**
  String get messagesContactReset;

  /// Explains messagesContactReset for an account that its server vouches for.
  ///
  /// In zh, this message translates to:
  /// **'可能是对方重新设置了加密，比如丢了手机又没有备份。也可能是服务器换上了自己的一份。这两种情况在手机上看起来一样。'**
  String get messagesContactResetText;

  /// Explains messagesContactReset for a key identity.
  ///
  /// In zh, this message translates to:
  /// **'可能是对方重新设置了加密，比如丢了手机。新的身份有对方的密钥证明，不会是服务器换的，但是拿到对方密钥的人也换得了。'**
  String get messagesContactResetKey;

  /// On the page of messagesContact: a warning.
  ///
  /// In zh, this message translates to:
  /// **'对方换了身份密钥'**
  String get messagesContactKeyReplaced;

  /// Explains messagesContactKeyReplaced.
  ///
  /// In zh, this message translates to:
  /// **'以前的密钥证明了新的这一把。可能是对方自己换的，也可能是拿到旧密钥的人换的。这两种情况在手机上看起来一样。'**
  String get messagesContactKeyReplacedText;

  /// On the page of messagesContact: a warning. The phone knows this key identity from another account.
  ///
  /// In zh, this message translates to:
  /// **'对方用了另一个账号'**
  String get messagesContactOtherAccount;

  /// Explains messagesContactOtherAccount.
  ///
  /// In zh, this message translates to:
  /// **'你的手机认识这个密钥身份，不过是在另一个账号上。可能是对方换了服务器，也可能是拿到对方密钥的人在这台服务器上注册的。这两种情况在手机上看起来一样。'**
  String get messagesContactOtherAccountText;

  /// Follows messagesContactOtherAccountText when the phone could not check the other account again.
  ///
  /// In zh, this message translates to:
  /// **'以前的那个账号现在查不到。对方要是在那边换过密钥，这里看不出来。'**
  String get messagesContactOtherUnchecked;

  /// Advice after the identity of a contact changed that the user had verified in person.
  ///
  /// In zh, this message translates to:
  /// **'以前的身份是你当面核对过的，最好再见一次面，扫对方手机上新的二维码。'**
  String get messagesContactMeetAgain;

  /// Advice after the identity of a contact changed.
  ///
  /// In zh, this message translates to:
  /// **'先当面或者打电话问一问，不要在聊天里问：在那里回答你的，就是拿着新身份的人。确认之前，什么都不会发给对方。'**
  String get messagesContactAsk;

  /// On the page of messagesContact: a warning after the chats were restored from the server only.
  ///
  /// In zh, this message translates to:
  /// **'没有在这台手机上确认过'**
  String get messagesContactUnconfirmed;

  /// Explains messagesContactUnconfirmed.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上的聊天是从服务器恢复的，不记得对方以前的身份。对方是谁，现在只能听服务器的。'**
  String get messagesContactUnconfirmedText;

  /// Advice below messagesContactUnconfirmedText.
  ///
  /// In zh, this message translates to:
  /// **'最好当面扫对方手机上的二维码，也可以打电话问清楚再确认。确认之前，什么都不会发给对方。'**
  String get messagesContactUnconfirmedAsk;

  /// On the page of messagesContact: passes by itself.
  ///
  /// In zh, this message translates to:
  /// **'对方正在更换密钥'**
  String get messagesContactUpdating;

  /// Explains messagesContactUpdating.
  ///
  /// In zh, this message translates to:
  /// **'一般几秒钟就好。这里会自己再看，不用你做什么。'**
  String get messagesContactUpdatingText;

  /// On the page of messagesContact: a key identity whose app has not published the proof yet.
  ///
  /// In zh, this message translates to:
  /// **'对方还拿不出身份证明'**
  String get messagesContactUnproven;

  /// Explains messagesContactUnproven.
  ///
  /// In zh, this message translates to:
  /// **'对方用的是密钥身份，应该由对方自己的密钥来证明，可是服务器拿不出这份证明。'**
  String get messagesContactUnprovenText;

  /// Advice below messagesContactUnprovenText.
  ///
  /// In zh, this message translates to:
  /// **'先当面扫对方手机上的二维码，才能和对方私聊，或者邀请对方进社群。对方的 App 联网以后会补上证明，也可以过一会儿再来看。'**
  String get messagesContactUnprovenAsk;

  /// Below messagesContactUnprovenText when the user verified the contact in person.
  ///
  /// In zh, this message translates to:
  /// **'你当面核对过，所以可以照常聊天。'**
  String get messagesContactUnprovenVerified;

  /// On the page of messagesContact: a warning.
  ///
  /// In zh, this message translates to:
  /// **'看不懂对方的身份证明'**
  String get messagesContactUpdateNeeded;

  /// Explains messagesContactUpdateNeeded.
  ///
  /// In zh, this message translates to:
  /// **'可能对方的 App 比你的新，也可能有人改动过这份证明。请先把 U社 更新到最新版本。'**
  String get messagesContactUpdateNeededText;

  /// Advice below messagesContactUpdateNeededText.
  ///
  /// In zh, this message translates to:
  /// **'更新以后再来看。在那之前，什么都不会发给对方。'**
  String get messagesContactAfterUpdate;

  /// On the page of messagesContact: a warning.
  ///
  /// In zh, this message translates to:
  /// **'对方的密钥泄露过'**
  String get messagesContactKeyLeaked;

  /// Explains messagesContactKeyLeaked.
  ///
  /// In zh, this message translates to:
  /// **'对方以前的一把密钥换成了两把不同的，说明别人也拿到过它。你的手机以前认识的那个身份，也不一定是对方的。'**
  String get messagesContactKeyLeakedText;

  /// On the page of messagesContact: a warning.
  ///
  /// In zh, this message translates to:
  /// **'对方的身份没有通过核对'**
  String get messagesContactNotRight;

  /// Explains messagesContactNotRight.
  ///
  /// In zh, this message translates to:
  /// **'服务器给出的身份证明不对：可能没有了，可能签名对不上，也可能是一份旧的。有人可能在冒充对方。对方删除了账号，也会这样。'**
  String get messagesContactNotRightText;

  /// Advice below messagesContactNotRightText: their app has to publish the proof again first.
  ///
  /// In zh, this message translates to:
  /// **'请当面扫对方手机上的二维码核对，扫的时候让对方的手机连着网。核对之前，什么都不会发给对方。'**
  String get messagesContactScanOnline;

  /// Advice below the warnings that only verifying in person ends.
  ///
  /// In zh, this message translates to:
  /// **'请当面扫对方手机上的二维码核对。核对之前，什么都不会发给对方。'**
  String get messagesContactScan;

  /// On the page that a link opens: a warning.
  ///
  /// In zh, this message translates to:
  /// **'链接和服务器说的不一样'**
  String get messagesContactLink;

  /// Explains messagesContactLink.
  ///
  /// In zh, this message translates to:
  /// **'链接里的身份，和服务器给出的不是同一个。可能链接是旧的，也可能链接或者服务器是假的。请向对方要一个新的链接，或者当面扫对方手机上的二维码。'**
  String get messagesContactLinkText;

  /// A fixed identifier of what is wrong with the identity of a contact, below the warning.
  ///
  /// In zh, this message translates to:
  /// **'反馈问题时请写上：{detail}'**
  String messagesContactDetail(String detail);

  /// Button that accepts the identity of a contact as it is now.
  ///
  /// In zh, this message translates to:
  /// **'确认是对方'**
  String get messagesContactConfirm;

  /// Title of the question before the identity of a contact is accepted.
  ///
  /// In zh, this message translates to:
  /// **'确认这就是对方？'**
  String get messagesContactConfirmTitle;

  /// Explains messagesContactConfirmTitle.
  ///
  /// In zh, this message translates to:
  /// **'确认以后，消息会发给现在的这个身份。还没有当面或者打电话问过，就先不要确认。'**
  String get messagesContactConfirmText;

  /// Shown for a moment after the user accepted the identity of a contact.
  ///
  /// In zh, this message translates to:
  /// **'已确认'**
  String get messagesContactConfirmed;

  /// Error: the user confirmed an identity that is not the present one any more.
  ///
  /// In zh, this message translates to:
  /// **'你看的时候，对方的身份又变了。下面是现在的情况，请重新看一遍。'**
  String get messagesContactChangedAgain;

  /// Error: there is nothing the user could confirm.
  ///
  /// In zh, this message translates to:
  /// **'这个身份不能直接确认，要当面扫码核对。'**
  String get messagesContactNotConfirmable;

  /// Error on the page of messagesContact.
  ///
  /// In zh, this message translates to:
  /// **'查不到这个账号，或者这台手机还没有核对过对方。'**
  String get messagesContactGone;

  /// Error on the page of messagesContact. The placeholder says why.
  ///
  /// In zh, this message translates to:
  /// **'现在查不到对方的身份。这不说明对方有什么问题。{reason}'**
  String messagesContactUnknown(String reason);

  /// Button at the alert of a private chat that opens the page of messagesContact.
  ///
  /// In zh, this message translates to:
  /// **'查看并确认'**
  String get messagesContactCheck;

  /// Button at the alert of a private chat that opens the page of messagesContact.
  ///
  /// In zh, this message translates to:
  /// **'查看原因'**
  String get messagesContactWhy;

  /// On the page of messagesContact, after the user scanned the QR code on the phone of the contact and it did not fit what the servers show.
  ///
  /// In zh, this message translates to:
  /// **'二维码和服务器说的不一样'**
  String get messagesContactScanned;

  /// Explains messagesContactScanned.
  ///
  /// In zh, this message translates to:
  /// **'你当面扫到的身份，和服务器给出的不是同一个。可能有人在冒充对方。也可能对方刚换过手机或者密钥，或者你扫到的是一个旧的二维码。'**
  String get messagesContactScannedText;

  /// Advice below messagesContactScannedText: scan again, or confirm after a phone call.
  ///
  /// In zh, this message translates to:
  /// **'请对方让手机连上网，重新打开二维码，你再扫一次。见不到面就打电话问清楚，不要在聊天里问。确认之前，什么都不会发给对方。'**
  String get messagesContactScannedAsk;

  /// Button that opens the page for scanning the QR code on the phone of a contact.
  ///
  /// In zh, this message translates to:
  /// **'当面扫码核对'**
  String get messagesVerify;

  /// Explains messagesVerify in the row that opens the page.
  ///
  /// In zh, this message translates to:
  /// **'见面时扫对方手机上的二维码，确定这个账号就是对方的'**
  String get messagesVerifyRow;

  /// Title of the page for scanning the QR code on the phone of a contact.
  ///
  /// In zh, this message translates to:
  /// **'当面核对'**
  String get messagesVerifyTitle;

  /// Below the picture of the camera on the page of messagesVerifyTitle: whose code to scan.
  ///
  /// In zh, this message translates to:
  /// **'核对 {name}'**
  String messagesVerifyWho(String name);

  /// What to scan on the page of messagesVerifyTitle. “我的” is the name of a tab, and “我的二维码” of a row on it.
  ///
  /// In zh, this message translates to:
  /// **'请对方在自己的手机上打开 U社，点“我的”里的“我的二维码”，当着你的面打开给你扫。照片、截图和别人发来的图都不算。'**
  String get messagesVerifyHint;

  /// On the page of messagesVerifyTitle, on a phone without a camera.
  ///
  /// In zh, this message translates to:
  /// **'当面核对只能用相机扫对方手机上的二维码，图片不算。请换一部有相机的手机登录，再来核对。'**
  String get messagesVerifyNoCamera;

  /// On the page of messagesVerifyTitle, after a code was scanned.
  ///
  /// In zh, this message translates to:
  /// **'正在核对'**
  String get messagesVerifyChecking;

  /// On the page of messagesVerifyTitle: the code fits.
  ///
  /// In zh, this message translates to:
  /// **'已当面核对 {name}'**
  String messagesVerifyDone(String name);

  /// As messagesVerifyDone, where the app knows no name.
  ///
  /// In zh, this message translates to:
  /// **'已当面核对这个账号'**
  String get messagesVerifyDoneNameless;

  /// Below messagesVerifyDone.
  ///
  /// In zh, this message translates to:
  /// **'让对方也扫一下你的二维码，对方的手机才能确定你是谁。'**
  String get messagesVerifyMutual;

  /// Button on the page of messagesVerifyTitle after a code that did not verify anybody.
  ///
  /// In zh, this message translates to:
  /// **'再扫一次'**
  String get messagesVerifyAgain;

  /// On the page of messagesVerifyTitle: the code is not of the account whose page the user came from.
  ///
  /// In zh, this message translates to:
  /// **'这是另一个账号的二维码'**
  String get messagesVerifyAnother;

  /// Explains messagesVerifyAnother.
  ///
  /// In zh, this message translates to:
  /// **'你刚才打开的是“{name}”，对方手机上是另一个账号，所以谁也没有核对。请现在就问对方：“{name}”是不是你的账号？'**
  String messagesVerifyAnotherText(String name);

  /// As messagesVerifyAnotherText, where the app knows no name.
  ///
  /// In zh, this message translates to:
  /// **'对方手机上的账号，不是你刚才打开的那一个，所以谁也没有核对。请现在就问对方：那个账号是不是你的？'**
  String get messagesVerifyAnotherNameless;

  /// Title of the row with the account ID in the code.
  ///
  /// In zh, this message translates to:
  /// **'扫到的账号'**
  String get messagesVerifyScanned;

  /// Title of the row with the ID of the account whose page the user came from.
  ///
  /// In zh, this message translates to:
  /// **'刚才打开的账号'**
  String get messagesVerifyOpened;

  /// Title of what to do when the other account belongs to the same person.
  ///
  /// In zh, this message translates to:
  /// **'对方说是'**
  String get messagesVerifyYes;

  /// Explains messagesVerifyYes.
  ///
  /// In zh, this message translates to:
  /// **'一个人可以有两个账号，也可能换过服务器。请对方登录你刚才打开的那个账号，再打开二维码给你扫。'**
  String get messagesVerifyYesText;

  /// Title of what to do when the other account belongs to somebody else.
  ///
  /// In zh, this message translates to:
  /// **'对方说不是'**
  String get messagesVerifyNo;

  /// Explains messagesVerifyNo.
  ///
  /// In zh, this message translates to:
  /// **'你刚才打开的那个账号在冒充对方。不要再和它聊，可以把它拉黑。'**
  String get messagesVerifyNoText;

  /// On the page of messagesVerifyTitle: what the code names is not what the servers show.
  ///
  /// In zh, this message translates to:
  /// **'对不上，先不要相信这个账号'**
  String get messagesVerifyMismatch;

  /// Explains messagesVerifyMismatch.
  ///
  /// In zh, this message translates to:
  /// **'二维码里的身份，和服务器给出的不是同一个。可能有人在冒充对方，也可能对方刚换过手机或者密钥，服务器给出的还是旧的。'**
  String get messagesVerifyMismatchText;

  /// What to do about messagesVerifyMismatch.
  ///
  /// In zh, this message translates to:
  /// **'请对方让手机连上网，关掉二维码再打开，你再扫一次。还是对不上，重要的事就当面说。手机会记住这次没有对上：你确认之前，什么都不会发给这个账号。'**
  String get messagesVerifyMismatchAsk;

  /// On the page of messagesVerifyTitle, below messagesContactUpdateNeededText.
  ///
  /// In zh, this message translates to:
  /// **'所以这次谁也没有核对。更新以后，请再扫一次。'**
  String get messagesVerifyUpdateText;

  /// On the page of messagesVerifyTitle: the app could not check the code, for example without a network.
  ///
  /// In zh, this message translates to:
  /// **'还没有核对成'**
  String get messagesVerifyFailed;

  /// On the page of messagesVerifyTitle.
  ///
  /// In zh, this message translates to:
  /// **'你刚才打开的私聊或者成员已经不在了，所以谁也没有核对。'**
  String get messagesVerifyGone;

  /// Title of a dialog on the page of messagesVerifyTitle.
  ///
  /// In zh, this message translates to:
  /// **'这是你自己的二维码'**
  String get messagesVerifyOwn;

  /// Text of the dialog of messagesVerifyOwn.
  ///
  /// In zh, this message translates to:
  /// **'请扫对方手机上的那一个。'**
  String get messagesVerifyOwnText;

  /// Title of a dialog on the page of messagesVerifyTitle: a code of something else.
  ///
  /// In zh, this message translates to:
  /// **'这不是账号的二维码'**
  String get messagesVerifyOther;

  /// Text of the dialog of messagesVerifyOther. “我的” is the name of a tab, and “我的二维码” of a row on it.
  ///
  /// In zh, this message translates to:
  /// **'请对方打开“我的”里的“我的二维码”。'**
  String get messagesVerifyOtherText;

  /// Text of a dialog on the page of messagesVerifyTitle: the code is not complete.
  ///
  /// In zh, this message translates to:
  /// **'请对方关掉二维码，再打开一次。'**
  String get messagesVerifyBrokenText;

  /// On the page for choosing the peer of a private chat, after the user verified somebody in person who is none of them.
  ///
  /// In zh, this message translates to:
  /// **'你核对的账号不在这段私聊里'**
  String get messagesChooseVerified;

  /// Explains messagesChooseVerified.
  ///
  /// In zh, this message translates to:
  /// **'{account}\n\n原来在这里和你聊的，可能是对方的另一个账号，也可能是别人。请现在就问对方。'**
  String messagesChooseVerifiedText(String account);

  /// Button at the alert of a private chat that came back from the server with more than one other account, and the title of the page that it opens.
  ///
  /// In zh, this message translates to:
  /// **'选择对方'**
  String get messagesChoose;

  /// At the top of the page for choosing the peer of a private chat.
  ///
  /// In zh, this message translates to:
  /// **'这段私聊是从服务器恢复的，手机分不出你原来在和哪个账号聊。名字是账号自己起的，谁都可以叫一样的名字，请看清账号 ID。最好先当面扫对方手机上的二维码。'**
  String get messagesChooseText;

  /// Title of the question after the user chose the peer of a private chat.
  ///
  /// In zh, this message translates to:
  /// **'确认这个账号是对方？'**
  String get messagesChooseTitle;

  /// Explains messagesChooseTitle.
  ///
  /// In zh, this message translates to:
  /// **'{account}\n\n选定以后，这段私聊只和这个账号继续，不能再改。选错了，消息就会发给别人。'**
  String messagesChooseConfirmText(String account);

  /// Button that confirms messagesChooseTitle.
  ///
  /// In zh, this message translates to:
  /// **'是对方'**
  String get messagesChooseConfirm;

  /// Shown for a moment after the user chose the peer of a private chat.
  ///
  /// In zh, this message translates to:
  /// **'已选定，可以继续聊了'**
  String get messagesChosen;

  /// Error: the account that the user chose left the chat.
  ///
  /// In zh, this message translates to:
  /// **'这个账号已经不在这段私聊里了。'**
  String get messagesChooseGone;

  /// Shown on the page for choosing the peer of a private chat when there is nothing to choose any more.
  ///
  /// In zh, this message translates to:
  /// **'对方已经选定了'**
  String get messagesChooseSettled;

  /// Title of the page that the link or QR code of a person opens.
  ///
  /// In zh, this message translates to:
  /// **'账号'**
  String get messagesPerson;

  /// Row with the name of the server that an account is on.
  ///
  /// In zh, this message translates to:
  /// **'服务器'**
  String get messagesPersonServer;

  /// Title of the question before the app asks the server of somebody whose link the user opened.
  ///
  /// In zh, this message translates to:
  /// **'对方在别的服务器上'**
  String get messagesPersonAsk;

  /// Explains messagesPersonAsk.
  ///
  /// In zh, this message translates to:
  /// **'要核对对方的身份，得去问 {server}。那台服务器会知道有人打开了这个链接，还有这个人用的是哪台服务器。链接要是专门发给你的，它就知道是你。'**
  String messagesPersonAskText(String server);

  /// Button that answers messagesPersonAsk.
  ///
  /// In zh, this message translates to:
  /// **'继续'**
  String get messagesPersonGoOn;

  /// Button on the page of a person.
  ///
  /// In zh, this message translates to:
  /// **'发起私聊'**
  String get messagesPersonChat;

  /// Button on the page of a person with whom the user has a private chat.
  ///
  /// In zh, this message translates to:
  /// **'打开私聊'**
  String get messagesPersonOpen;

  /// Button on the page of a person whose link does not fit what the servers show.
  ///
  /// In zh, this message translates to:
  /// **'仍然发起私聊'**
  String get messagesPersonAnyway;

  /// Title of the question after messagesPersonAnyway.
  ///
  /// In zh, this message translates to:
  /// **'链接对不上，仍然发起私聊？'**
  String get messagesPersonAnywayTitle;

  /// Explains messagesPersonAnywayTitle.
  ///
  /// In zh, this message translates to:
  /// **'收到你消息的，可能不是给你链接的那个人。'**
  String get messagesPersonAnywayText;

  /// Hint of the field on the page where the user chooses where to forward a message: it finds private chats and communities.
  ///
  /// In zh, this message translates to:
  /// **'按名字或账号 ID 找'**
  String get messagesForwardFind;

  /// Heading of the private chats on the page where the user chooses where to forward a message.
  ///
  /// In zh, this message translates to:
  /// **'私聊'**
  String get messagesForwardChats;

  /// Row that shows all of the private chats where only the latest ones are in the list. Count is more than 6.
  ///
  /// In zh, this message translates to:
  /// **'全部 {count} 个私聊'**
  String messagesForwardAllChats(int count);

  /// In place of the list when nothing fits what the user typed.
  ///
  /// In zh, this message translates to:
  /// **'没有找到这样的私聊或社群'**
  String get messagesForwardNotFound;

  /// In place of the list for a user without a private chat and without a community.
  ///
  /// In zh, this message translates to:
  /// **'还没有可以转发的地方'**
  String get messagesForwardNowhere;

  /// What to do about messagesForwardNowhere.
  ///
  /// In zh, this message translates to:
  /// **'先发起一段私聊，或者加入一个社群。'**
  String get messagesForwardNowhereText;

  /// Title of the page that shows the place and the content before the message goes. The place is right below it.
  ///
  /// In zh, this message translates to:
  /// **'转发给'**
  String get messagesForwardTo;

  /// Below the name of a community: the channel of it that a message is forwarded to.
  ///
  /// In zh, this message translates to:
  /// **'频道“{name}”'**
  String messagesForwardChannel(String name);

  /// Below the content of a message that the user forwards.
  ///
  /// In zh, this message translates to:
  /// **'只发内容，不带原来是谁写的、从哪里来的。'**
  String get messagesForwardNote;

  /// Below the content of a message that the user forwards, when that is a file, a picture or a voice message that has to come first.
  ///
  /// In zh, this message translates to:
  /// **'它还不在这台手机上，会先下载，再转发。'**
  String get messagesForwardDownload;

  /// Below a voice message that the user forwards to a private chat, when it cannot go right away.
  ///
  /// In zh, this message translates to:
  /// **'现在连不上对方的手机，语音等连上以后再发。'**
  String get messagesForwardVoiceWaits;

  /// Below the progress of the download after the user has pressed the button to forward a file.
  ///
  /// In zh, this message translates to:
  /// **'下载完就转发。离开这一页，就不转发了。'**
  String get messagesForwardWaiting;

  /// At the bottom of the screen after a message was forwarded.
  ///
  /// In zh, this message translates to:
  /// **'已转发'**
  String get messagesForwarded;

  /// On the page that forwards a message, when it was recalled or deleted meanwhile.
  ///
  /// In zh, this message translates to:
  /// **'这条消息已经不在了'**
  String get messagesForwardGone;

  /// Explains messagesForwardGone.
  ///
  /// In zh, this message translates to:
  /// **'它被撤回或者删除了，不能再转发。'**
  String get messagesForwardGoneText;

  /// Title of the page with the accounts that the user blocked.
  ///
  /// In zh, this message translates to:
  /// **'拉黑名单'**
  String get messagesBlockedTitle;

  /// Shown on the page of blocked accounts when there are none.
  ///
  /// In zh, this message translates to:
  /// **'没有拉黑任何人'**
  String get messagesBlockedEmpty;

  /// Above the list of those whom the user has blocked, each with a button that unblocks them.
  ///
  /// In zh, this message translates to:
  /// **'取消拉黑以后，私聊里漏掉的消息，服务器还留着的会补上；社群里漏掉的不会。'**
  String get messagesBlockedAfter;

  /// Below the title of the empty list of blocked accounts.
  ///
  /// In zh, this message translates to:
  /// **'拉黑一个人以后，对方的消息和请求都不再送到你这里，在社群里也看不到对方说的话。在私聊信息和成员资料里可以拉黑。'**
  String get messagesBlockedNoneText;

  /// Stands for the account ID of a blocked account that the user knows only from a member list.
  ///
  /// In zh, this message translates to:
  /// **'来自社群的成员列表'**
  String get messagesBlockedFromMembers;
}

class _MessagesLocalizationsDelegate
    extends LocalizationsDelegate<MessagesLocalizations> {
  const _MessagesLocalizationsDelegate();

  @override
  Future<MessagesLocalizations> load(Locale locale) {
    return SynchronousFuture<MessagesLocalizations>(
      lookupMessagesLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_MessagesLocalizationsDelegate old) => false;
}

MessagesLocalizations lookupMessagesLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return MessagesLocalizationsEn();
    case 'zh':
      return MessagesLocalizationsZh();
  }

  throw FlutterError(
    'MessagesLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
