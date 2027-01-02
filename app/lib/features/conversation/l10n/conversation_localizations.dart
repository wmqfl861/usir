// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'conversation_localizations_en.dart';
import 'conversation_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of ConversationLocalizations
/// returned by `ConversationLocalizations.of(context)`.
///
/// Applications need to include `ConversationLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/conversation_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: ConversationLocalizations.localizationsDelegates,
///   supportedLocales: ConversationLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the ConversationLocalizations.supportedLocales
/// property.
abstract class ConversationLocalizations {
  ConversationLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static ConversationLocalizations of(BuildContext context) {
    return Localizations.of<ConversationLocalizations>(
      context,
      ConversationLocalizations,
    )!;
  }

  static const LocalizationsDelegate<ConversationLocalizations> delegate =
      _ConversationLocalizationsDelegate();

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

  /// The line above the first message of today.
  ///
  /// In zh, this message translates to:
  /// **'今天'**
  String get conversationToday;

  /// The line above the first message the user has not read.
  ///
  /// In zh, this message translates to:
  /// **'以下是新消息'**
  String get conversationNewMessages;

  /// A line below the history that somebody else handed over, or whose keys came from a backup.
  ///
  /// In zh, this message translates to:
  /// **'以上是这台手机来到这里之前的消息，App 核实不了是谁写的。'**
  String get conversationHandedOver;

  /// A line above the first of some messages that somebody else handed over, or whose keys came from a backup. The app could check who wrote those before it.
  ///
  /// In zh, this message translates to:
  /// **'从这里开始，App 核实不了消息是谁写的，因为那时这台手机不在这里。'**
  String get conversationHandedOverFrom;

  /// A line below the last of such messages, when there is a line above the first of them, too.
  ///
  /// In zh, this message translates to:
  /// **'从这里开始，App 又能核实消息是谁写的了。'**
  String get conversationHandedOverTo;

  /// Above the first message of a conversation.
  ///
  /// In zh, this message translates to:
  /// **'会话从这里开始'**
  String get conversationBeginning;

  /// In place of the messages of a conversation without any.
  ///
  /// In zh, this message translates to:
  /// **'还没有消息'**
  String get conversationEmpty;

  /// Above the oldest message that is left.
  ///
  /// In zh, this message translates to:
  /// **'更早的消息过了保留期，服务器上已经没有了'**
  String get conversationHistoryDeleted;

  /// Above the first message that a new member of a channel sees.
  ///
  /// In zh, this message translates to:
  /// **'群主没有开放加入之前的消息'**
  String get conversationHistoryOff;

  /// Above the first message that a new member of a channel sees.
  ///
  /// In zh, this message translates to:
  /// **'你加入时没有拿到更早消息的密钥，只能看到加入之后的'**
  String get conversationHistoryWithoutKeys;

  /// Above the first message of a conversation in a backup file.
  ///
  /// In zh, this message translates to:
  /// **'备份文件里没有更早的消息了'**
  String get conversationArchiveStart;

  /// Above the first message of a channel on a phone that is not logged in any more: nothing comes to it.
  ///
  /// In zh, this message translates to:
  /// **'更早的消息不在这台手机上'**
  String get conversationPhoneStart;

  /// In place of the messages of a channel on a phone that is not logged in any more, when it has none.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上没有这里的消息'**
  String get conversationPhoneEmpty;

  /// Above the oldest message that is loaded; a tap tries again.
  ///
  /// In zh, this message translates to:
  /// **'没有取到更早的消息，点这里再试'**
  String get conversationOlderFailed;

  /// Below the newest message that is loaded; a tap tries again.
  ///
  /// In zh, this message translates to:
  /// **'没有取到后面的消息，点这里再试'**
  String get conversationNewerFailed;

  /// A line where messages are missing that came while the phone was offline.
  ///
  /// In zh, this message translates to:
  /// **'这里还有一段消息没有取来'**
  String get conversationGap;

  /// A line where messages are missing after fetching them failed; a tap tries again.
  ///
  /// In zh, this message translates to:
  /// **'这里有一段消息没有取到，点这里再试'**
  String get conversationGapFailed;

  /// A line where messages are missing on a phone that is not logged in any more: nothing comes to it.
  ///
  /// In zh, this message translates to:
  /// **'这里有一段消息不在这台手机上'**
  String get conversationPhoneGap;

  /// A line where messages are missing in a conversation of a backup file.
  ///
  /// In zh, this message translates to:
  /// **'这里有一段消息，备份文件里没有'**
  String get conversationArchiveGap;

  /// A line in a private chat: the request was accepted.
  ///
  /// In zh, this message translates to:
  /// **'私聊已经建立，可以互相发消息了'**
  String get conversationChatStarted;

  /// A line in a private chat.
  ///
  /// In zh, this message translates to:
  /// **'对方退出了这段私聊'**
  String get conversationPeerLeft;

  /// A line in a private chat: the operator of the user's server blocked the server of the peer.
  ///
  /// In zh, this message translates to:
  /// **'你的服务器不再和对方的服务器来往，这段私聊结束了'**
  String get conversationServerBlocked;

  /// A line in a private chat.
  ///
  /// In zh, this message translates to:
  /// **'你确认了对方的新身份，之后的消息都发给新的身份'**
  String get conversationPeerConfirmed;

  /// A line in a channel. Stands after the text of conversationMembers or conversationMembersUnnamed.
  ///
  /// In zh, this message translates to:
  /// **'{who}被邀请进社群'**
  String conversationMemberInvited(String who);

  /// A line in a channel.
  ///
  /// In zh, this message translates to:
  /// **'{name} 加入了社群'**
  String conversationMemberJoined(String name);

  /// A line in a channel.
  ///
  /// In zh, this message translates to:
  /// **'{name} 退出了社群'**
  String conversationMemberLeft(String name);

  /// A line in a channel. Stands after the text of conversationMembers or conversationMembersUnnamed.
  ///
  /// In zh, this message translates to:
  /// **'{who}被移出社群'**
  String conversationMemberRemoved(String who);

  /// A line in a channel. Stands after the text of conversationMembers or conversationMembersUnnamed.
  ///
  /// In zh, this message translates to:
  /// **'{who}被移出社群并拉黑'**
  String conversationMemberBanned(String who);

  /// Added to a change of the members that neither the owner, an admin nor the member caused.
  ///
  /// In zh, this message translates to:
  /// **'{what}，由服务器运营者执行'**
  String conversationByOperator(String what);

  /// Who was invited, removed or banned, at the start of a sentence that goes on with that. One member, or several of whom only one is named. The count has all of them.
  ///
  /// In zh, this message translates to:
  /// **'{others, plural, =0{{name} } other{{name} 等 {count} 人}}'**
  String conversationMembers(String name, int others, int count);

  /// The same when this phone knows the name of none of them.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, =1{一名成员} other{{count} 名成员}}'**
  String conversationMembersUnnamed(int count);

  /// Stands for the name of a member that this phone does not know, at the start of a sentence.
  ///
  /// In zh, this message translates to:
  /// **'一名成员'**
  String get conversationSomebody;

  /// A line in a channel.
  ///
  /// In zh, this message translates to:
  /// **'频道改名为“{name}”'**
  String conversationChannelRenamed(String name);

  /// A line in a channel.
  ///
  /// In zh, this message translates to:
  /// **'从这里开始，消息端到端加密'**
  String get conversationEncrypted;

  /// A line in place of a message.
  ///
  /// In zh, this message translates to:
  /// **'你撤回了一条消息'**
  String get conversationRecalledOwn;

  /// A line in place of a message, in a private chat.
  ///
  /// In zh, this message translates to:
  /// **'对方撤回了一条消息'**
  String get conversationRecalledPeer;

  /// A line in place of a message, in a channel.
  ///
  /// In zh, this message translates to:
  /// **'{name} 撤回了一条消息'**
  String conversationRecalledBy(String name);

  /// A line in place of a message, in a channel.
  ///
  /// In zh, this message translates to:
  /// **'管理员删除了一条消息'**
  String get conversationDeletedByAdmin;

  /// A line in place of a message, in a channel.
  ///
  /// In zh, this message translates to:
  /// **'管理员删除了你的一条消息'**
  String get conversationDeletedOwn;

  /// A line in place of a message.
  ///
  /// In zh, this message translates to:
  /// **'服务器运营者删除了一条消息'**
  String get conversationDeletedByOperator;

  /// In place of a message of the user in a channel that the operator of the community's server deleted. A tap opens the page that says why.
  ///
  /// In zh, this message translates to:
  /// **'服务器运营者删除了你的一条消息，点这里看为什么'**
  String get conversationDeletedOwnByOperator;

  /// Below an encrypted message that the operator of the community's server deleted there. Phones that have it keep it.
  ///
  /// In zh, this message translates to:
  /// **'服务器运营者删除了这条消息，这台手机上还留着'**
  String get conversationDeletedStillHere;

  /// Button below conversationDeletedStillHere, for a message of the user: opens the page that says why the operator deleted it.
  ///
  /// In zh, this message translates to:
  /// **'看为什么'**
  String get conversationWhyDeleted;

  /// In place of a message that this phone cannot read yet.
  ///
  /// In zh, this message translates to:
  /// **'这条消息的密钥还没有到，到了会自动显示'**
  String get conversationKeyMissing;

  /// In place of a message in a channel whose key this phone does not have, and that was sent before the user joined or right afterwards, or before they logged in on this phone, such as after they had lost another one: the phone that sent it did not know that there was this one to give the key to. The key may still come with the history that an admin hands over, or never.
  ///
  /// In zh, this message translates to:
  /// **'发这条消息时，你还没有进来或者刚进来，或者还没有在这台手机上登录，所以读不出来。一直这样的话，可以请对方再发一次'**
  String get conversationNotThereYet;

  /// In place of a message.
  ///
  /// In zh, this message translates to:
  /// **'这条消息损坏了，读不出来'**
  String get conversationDamaged;

  /// In place of a message of a kind that this version of the app does not know.
  ///
  /// In zh, this message translates to:
  /// **'这种消息要更新 App 之后才能看'**
  String get conversationUnknown;

  /// A line in place of a message.
  ///
  /// In zh, this message translates to:
  /// **'有一条没有加密的消息，不能确定是谁写的'**
  String get conversationNotEncrypted;

  /// A line in place of a message.
  ///
  /// In zh, this message translates to:
  /// **'有一条消息来自没有经过核实的设备，不能确定是谁写的'**
  String get conversationUnknownDevice;

  /// Button that shows the text of a message although nobody can say who wrote it.
  ///
  /// In zh, this message translates to:
  /// **'显示内容'**
  String get conversationShowAnyway;

  /// Above the text of a message of which nobody can say who wrote it.
  ///
  /// In zh, this message translates to:
  /// **'内容可能是伪造的，不要当真'**
  String get conversationMaybeMadeUp;

  /// Below a message.
  ///
  /// In zh, this message translates to:
  /// **'来自更换密钥之前的备份，核实不了是谁写的'**
  String get conversationOldBackup;

  /// Stands for the name of the sender of a message that has none.
  ///
  /// In zh, this message translates to:
  /// **'没有名字的成员'**
  String get conversationNameless;

  /// What screen readers say for the picture beside a message in a channel, which opens the page about its sender.
  ///
  /// In zh, this message translates to:
  /// **'{name} 的资料'**
  String conversationOpenMember(String name);

  /// What screen readers say that a long press on the picture beside a message does.
  ///
  /// In zh, this message translates to:
  /// **'提醒这个人'**
  String get conversationMention;

  /// Beside the name of the owner of the community.
  ///
  /// In zh, this message translates to:
  /// **'群主'**
  String get conversationOwner;

  /// Beside the name of an admin of the community.
  ///
  /// In zh, this message translates to:
  /// **'管理员'**
  String get conversationAdmin;

  /// Button below the beginning of a very long message.
  ///
  /// In zh, this message translates to:
  /// **'查看全文'**
  String get conversationWholeText;

  /// Title of the page with the whole text of a very long message.
  ///
  /// In zh, this message translates to:
  /// **'消息全文'**
  String get conversationWholeTextTitle;

  /// A message that is an image, on one line.
  ///
  /// In zh, this message translates to:
  /// **'[图片]'**
  String get conversationImage;

  /// A message that is a voice message, on one line.
  ///
  /// In zh, this message translates to:
  /// **'[语音]'**
  String get conversationVoice;

  /// A message that is a video, on one line.
  ///
  /// In zh, this message translates to:
  /// **'[视频]'**
  String get conversationVideo;

  /// A message that is a file, on one line.
  ///
  /// In zh, this message translates to:
  /// **'[文件] {name}'**
  String conversationFile(String name);

  /// A message of a kind that this version of the app does not know, on one line.
  ///
  /// In zh, this message translates to:
  /// **'[更新 App 之后才能看]'**
  String get conversationUnknownKind;

  /// A quoted message that was recalled or deleted.
  ///
  /// In zh, this message translates to:
  /// **'[已撤回]'**
  String get conversationRecalled;

  /// In an answer, in place of the message that it quotes.
  ///
  /// In zh, this message translates to:
  /// **'看不到原来的消息'**
  String get conversationQuoteMissing;

  /// What screen readers say for the message that another one answers, above that one. The name can be conversationMe or conversationPeer.
  ///
  /// In zh, this message translates to:
  /// **'引用{name}的话：{text}'**
  String conversationQuoteRead(String name, String text);

  /// How a message travelled: straight from phone to phone.
  ///
  /// In zh, this message translates to:
  /// **'直连'**
  String get conversationDirect;

  /// How a message travelled: through relays that keep nothing.
  ///
  /// In zh, this message translates to:
  /// **'经中继'**
  String get conversationRelayed;

  /// How a message travelled: through the servers, which keep it encrypted.
  ///
  /// In zh, this message translates to:
  /// **'经服务器'**
  String get conversationViaServer;

  /// How far a message is: it waits on this phone.
  ///
  /// In zh, this message translates to:
  /// **'待发送'**
  String get conversationWaiting;

  /// How far a message is.
  ///
  /// In zh, this message translates to:
  /// **'发送中'**
  String get conversationSending;

  /// How far a message is: it left this phone.
  ///
  /// In zh, this message translates to:
  /// **'已发出'**
  String get conversationSent;

  /// How far a message is: the other phone has it.
  ///
  /// In zh, this message translates to:
  /// **'已送达'**
  String get conversationDelivered;

  /// How far a message is: the app asks whether it may go through the server.
  ///
  /// In zh, this message translates to:
  /// **'等你确认'**
  String get conversationAsks;

  /// How far a message is: the server deleted it before the other phone fetched it.
  ///
  /// In zh, this message translates to:
  /// **'对方未收到'**
  String get conversationNotReceived;

  /// How far a message is.
  ///
  /// In zh, this message translates to:
  /// **'发送失败'**
  String get conversationFailed;

  /// How far a message in a channel is: the server did not answer when the phone sent it, so nobody knows whether the others have it. Below it says why the phone does not send it again by itself.
  ///
  /// In zh, this message translates to:
  /// **'可能已发出'**
  String get conversationMayBeSent;

  /// How far a message is: the user wanted to recall it, and the server refused. Everybody can still see it.
  ///
  /// In zh, this message translates to:
  /// **'没有撤回'**
  String get conversationNotRecalled;

  /// Below a message that the user wanted to recall. The reason is a whole sentence of its own.
  ///
  /// In zh, this message translates to:
  /// **'没有撤回，大家还看得到。{reason}'**
  String conversationNotRecalledText(String reason);

  /// Button below a message that says conversationNotRecalledText. It does not ask again whether the user is sure.
  ///
  /// In zh, this message translates to:
  /// **'再撤回一次'**
  String get conversationRecallAgain;

  /// Below a message that waits.
  ///
  /// In zh, this message translates to:
  /// **'连不上服务器，连上以后自动发出。'**
  String get conversationWaitsForNetwork;

  /// Below a message that waits: the user said no to the server.
  ///
  /// In zh, this message translates to:
  /// **'对方现在连不上，这一条留在手机上等。对方打开 App 以后自动发出。'**
  String get conversationWaitsByMyChoice;

  /// Below a message that waits.
  ///
  /// In zh, this message translates to:
  /// **'对方现在连不上，而且选了“绝不使用服务器”。这一条留在手机上等，对方打开 App 以后自动发出。'**
  String get conversationWaitsByPeerChoice;

  /// Below a message that waits.
  ///
  /// In zh, this message translates to:
  /// **'对方现在连不上，你们都选了“绝不使用服务器”。这一条留在手机上等，对方打开 App 以后自动发出。'**
  String get conversationWaitsByBothChoices;

  /// Below a message that waits.
  ///
  /// In zh, this message translates to:
  /// **'对方现在连不上，还不知道对方是不是选了“绝不使用服务器”。这一条留在手机上等，对方打开 App 以后自动发出。'**
  String get conversationWaitsForPeerChoice;

  /// Below a message that waits.
  ///
  /// In zh, this message translates to:
  /// **'对方的身份还没有确认。确认以后自动发出。'**
  String get conversationWaitsForIdentity;

  /// Below a message with a file that waits.
  ///
  /// In zh, this message translates to:
  /// **'对方现在连不上，文件又超过了服务器能收的大小。这一条留在手机上等，对方打开 App 以后自动发出。'**
  String get conversationWaitsForLargeFile;

  /// Below a message with a file that the other phone has yet to ask for.
  ///
  /// In zh, this message translates to:
  /// **'对方收到了这一条，还没有下载文件。对方点下载以后，文件才发过去。'**
  String get conversationWaitsForDownload;

  /// Below a message that waits for the user, with a button that sends it.
  ///
  /// In zh, this message translates to:
  /// **'这条消息是从备份里来的，当时还没有发出。'**
  String get conversationWaitsFromBackup;

  /// Below a message: the question whether it may go through the server although the user chose never to use it.
  ///
  /// In zh, this message translates to:
  /// **'对方现在连不上。允许这一条经服务器转交吗？服务器只存密文，看不到内容。'**
  String get conversationAsksText;

  /// Button that lets one message go through the server.
  ///
  /// In zh, this message translates to:
  /// **'允许这一条'**
  String get conversationAllow;

  /// Button and menu entry of a message that waits because the user chose never to use the server: an exception for this one.
  ///
  /// In zh, this message translates to:
  /// **'允许这一条经服务器'**
  String get conversationAllowServer;

  /// Button that keeps one message on the phone until the other phone can be reached.
  ///
  /// In zh, this message translates to:
  /// **'继续等'**
  String get conversationKeepWaiting;

  /// Button below the last message of a private chat that waits for the other phone: sends a reminder that asks the other person to open the app. The setting for it is meNudges.
  ///
  /// In zh, this message translates to:
  /// **'叫对方上线'**
  String get conversationNudge;

  /// The same button once the user has done that, below conversationNudgedAt.
  ///
  /// In zh, this message translates to:
  /// **'再叫一次'**
  String get conversationNudgeAgain;

  /// Title of the question that conversationNudge opens.
  ///
  /// In zh, this message translates to:
  /// **'叫对方打开 App？'**
  String get conversationNudgeAsk;

  /// In that question.
  ///
  /// In zh, this message translates to:
  /// **'这会给对方的手机发一条提醒，写明是你在叫，不带消息内容。提醒要经过服务器和手机系统的推送。对方可能关掉了这种提醒，响没响，App 也不知道。'**
  String get conversationNudgeText;

  /// The button of that question.
  ///
  /// In zh, this message translates to:
  /// **'发提醒'**
  String get conversationNudgeSend;

  /// Shows for a moment. It is with the server; whether the other phone gets it, nobody learns.
  ///
  /// In zh, this message translates to:
  /// **'提醒发出去了'**
  String get conversationNudgeSent;

  /// Below the message that waits, once the user has used conversationNudge.
  ///
  /// In zh, this message translates to:
  /// **'{time} 叫过对方'**
  String conversationNudgedAt(String time);

  /// Button that sends a message that waits.
  ///
  /// In zh, this message translates to:
  /// **'发送'**
  String get conversationSendNow;

  /// Button that sends a message or a file again that may have arrived already (conversationMayBeSent). Then others may see it twice, as it says above the button.
  ///
  /// In zh, this message translates to:
  /// **'再发一次'**
  String get conversationSendAgain;

  /// Below a message.
  ///
  /// In zh, this message translates to:
  /// **'服务器的保留期过了，对方还没有来取，服务器已经把它删掉。对方打开 App 以后会自动再发一次。'**
  String get conversationNotReceivedText;

  /// What screen readers say for an image.
  ///
  /// In zh, this message translates to:
  /// **'图片'**
  String get conversationImageLabel;

  /// In place of an image.
  ///
  /// In zh, this message translates to:
  /// **'没有取到图片，点这里再试'**
  String get conversationImageFailed;

  /// In place of an image whose small version does not come. The image itself may.
  ///
  /// In zh, this message translates to:
  /// **'没有预览，点这里打开图片'**
  String get conversationImageNoPreview;

  /// In place of an image whose file is damaged or of an unknown kind.
  ///
  /// In zh, this message translates to:
  /// **'这张图片打不开'**
  String get conversationImageBroken;

  /// In place of an image that nobody has any more.
  ///
  /// In zh, this message translates to:
  /// **'图片已经不在了'**
  String get conversationImageGone;

  /// What screen readers say for a voice message.
  ///
  /// In zh, this message translates to:
  /// **'语音，{length}'**
  String conversationVoiceLabel(String length);

  /// What a tap on a voice message does, for screen readers, which say it after their own words for the tap: Double tap to play.
  ///
  /// In zh, this message translates to:
  /// **'播放'**
  String get conversationVoicePlay;

  /// What a tap on a voice message does while it plays, as conversationVoicePlay.
  ///
  /// In zh, this message translates to:
  /// **'暂停'**
  String get conversationVoicePause;

  /// On a voice message that is neither on the phone nor anywhere else.
  ///
  /// In zh, this message translates to:
  /// **'语音已经不在了'**
  String get conversationVoiceGone;

  /// On a voice message that the phone cannot play.
  ///
  /// In zh, this message translates to:
  /// **'这条语音放不出来'**
  String get conversationVoiceBroken;

  /// Stands for the name of a file that has none.
  ///
  /// In zh, this message translates to:
  /// **'没有名字的文件'**
  String get conversationFileNameless;

  /// Button that fetches a file.
  ///
  /// In zh, this message translates to:
  /// **'下载'**
  String get conversationDownload;

  /// Button that stops fetching a file.
  ///
  /// In zh, this message translates to:
  /// **'停止下载'**
  String get conversationStopDownload;

  /// How much of a file has come or gone.
  ///
  /// In zh, this message translates to:
  /// **'{done}，共 {total}'**
  String conversationProgress(String done, String total);

  /// Below the name of a file.
  ///
  /// In zh, this message translates to:
  /// **'已暂停，对方打开 App 以后自动继续'**
  String get conversationPaused;

  /// The same in a private chat with somebody whom the user has blocked.
  ///
  /// In zh, this message translates to:
  /// **'已暂停，取消拉黑以后自动继续'**
  String get conversationPausedBlocked;

  /// The same in a private chat where the identity of the other person has changed or is not confirmed yet.
  ///
  /// In zh, this message translates to:
  /// **'已暂停，确认对方的身份以后自动继续'**
  String get conversationPausedIdentity;

  /// Below the name of a file.
  ///
  /// In zh, this message translates to:
  /// **'没有下载成功'**
  String get conversationDownloadFailed;

  /// Below a file or a voice message that did not come to this phone, because the storage of the phone is full.
  ///
  /// In zh, this message translates to:
  /// **'没有下载成功，手机的空间不够了'**
  String get conversationDownloadNoSpace;

  /// Below a file or a voice message that did not come to this phone, because the server gave another file than the message tells of.
  ///
  /// In zh, this message translates to:
  /// **'没有下载成功，服务器给的和发送者发的不一样'**
  String get conversationDownloadNotAsSent;

  /// On a page about an image or a file: why it did not come to this phone.
  ///
  /// In zh, this message translates to:
  /// **'服务器给的文件和发送者发的不一样，没有收下。可以请对方再发一次。'**
  String get conversationFileNotAsSent;

  /// Below the name of a file that nobody has any more.
  ///
  /// In zh, this message translates to:
  /// **'文件已经不在了'**
  String get conversationFileGone;

  /// In place of an image that a backup file does not have.
  ///
  /// In zh, this message translates to:
  /// **'备份文件里没有这张图片'**
  String get conversationArchiveNoImage;

  /// On a voice message that a backup file does not have.
  ///
  /// In zh, this message translates to:
  /// **'备份文件里没有这条语音'**
  String get conversationArchiveNoVoice;

  /// Below the name of a file that a backup file does not have.
  ///
  /// In zh, this message translates to:
  /// **'备份文件里没有这个文件'**
  String get conversationArchiveNoFile;

  /// Below the small version of an image, on the page that is there to show all of it.
  ///
  /// In zh, this message translates to:
  /// **'备份文件里只有这张小图'**
  String get conversationArchiveOnlySmall;

  /// In place of an image that did not come before the account moved on, or was logged out. Nothing comes to this phone any more.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上没有这张图片'**
  String get conversationPhoneNoImage;

  /// In place of a voice message, as conversationPhoneNoImage.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上没有这条语音'**
  String get conversationPhoneNoVoice;

  /// In place of a file, as conversationPhoneNoImage.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上没有这个文件'**
  String get conversationPhoneNoFile;

  /// Below the small version of an image, on the page that is there to show all of it. Nothing comes to this phone any more.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上只有这张小图'**
  String get conversationPhoneOnlySmall;

  /// Why a file did not go. The limit is none where the app does not know it.
  ///
  /// In zh, this message translates to:
  /// **'{limit, select, none{文件太大了。} other{文件太大了，最大只能 {limit}。}}'**
  String conversationFileTooLarge(String limit);

  /// Why the file that the user chose in the dialog of the phone did not go.
  ///
  /// In zh, this message translates to:
  /// **'读不了这个文件。它可能只存在网盘里，先下载到手机上再试。'**
  String get conversationFileUnreadable;

  /// Why a file that the user chose did not go.
  ///
  /// In zh, this message translates to:
  /// **'这个文件是空的，没有内容可以发。'**
  String get conversationFileEmpty;

  /// Below an own message that waited for so long that the server has deleted its picture, voice message or file. A button beside it sends it again.
  ///
  /// In zh, this message translates to:
  /// **'这条消息几天都没有发出去，服务器不再留着它的文件。再发一次会重新上传。'**
  String get conversationFileExpired;

  /// Below an own message with a picture, voice message or file that came with a backup which did not have the file.
  ///
  /// In zh, this message translates to:
  /// **'它的文件不在这台手机上，所以发不出去。'**
  String get conversationFileNotHere;

  /// Why the server did not take a file. The limit is none where the app does not know it.
  ///
  /// In zh, this message translates to:
  /// **'社群的文件空间{limit, select, none{} other{（{limit}）}}用完了。群主或管理员删掉一些群文件以后，可以再上传。'**
  String conversationSpaceCommunity(String limit);

  /// Why the server did not take a file: one member can take only so much. The limit is none where the app does not know it.
  ///
  /// In zh, this message translates to:
  /// **'你在这个社群里的文件空间{limit, select, none{} other{（{limit}）}}用完了。删掉一些自己上传的群文件以后，可以再上传。'**
  String conversationSpaceMember(String limit);

  /// Why the server did not take a file: all files of an account can take only so much. The limit is none where the app does not know it.
  ///
  /// In zh, this message translates to:
  /// **'你的账号的文件空间{limit, select, none{} other{（{limit}）}}用完了。删掉一些自己上传的群文件以后，可以再上传。'**
  String conversationSpaceAccount(String limit);

  /// Why the server did not take a file, where it does not say whose space is used up.
  ///
  /// In zh, this message translates to:
  /// **'服务器上的文件空间用完了。'**
  String get conversationSpaceUnknown;

  /// Hint in the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'发消息'**
  String get conversationField;

  /// Button that sends what the user wrote.
  ///
  /// In zh, this message translates to:
  /// **'发送'**
  String get conversationSend;

  /// Button that shows the emoji instead of the keyboard.
  ///
  /// In zh, this message translates to:
  /// **'表情'**
  String get conversationEmoji;

  /// Button that shows the keyboard instead of the emoji.
  ///
  /// In zh, this message translates to:
  /// **'键盘'**
  String get conversationKeyboard;

  /// Button beside the field for writing, a microphone: a bar to hold down while speaking takes the place of the field.
  ///
  /// In zh, this message translates to:
  /// **'发语音'**
  String get conversationSpeak;

  /// On the bar in place of the field for writing. The user holds it down while they speak.
  ///
  /// In zh, this message translates to:
  /// **'按住说话'**
  String get conversationVoiceHold;

  /// For screen readers in place of conversationVoiceHold: a tap starts the recording.
  ///
  /// In zh, this message translates to:
  /// **'录语音'**
  String get conversationVoiceRecord;

  /// While the user holds the bar down and speaks.
  ///
  /// In zh, this message translates to:
  /// **'松开发送，上滑取消'**
  String get conversationVoiceReleaseSend;

  /// While the user holds the bar down and has slid their finger up.
  ///
  /// In zh, this message translates to:
  /// **'松开取消'**
  String get conversationVoiceReleaseDiscard;

  /// While the phone records without a finger on the bar.
  ///
  /// In zh, this message translates to:
  /// **'正在录音'**
  String get conversationVoiceRecording;

  /// In the last seconds before a voice message is as long as it can be.
  ///
  /// In zh, this message translates to:
  /// **'还能说 {seconds} 秒'**
  String conversationVoiceLeft(int seconds);

  /// A voice message is as long as it can be, and the recording has stopped.
  ///
  /// In zh, this message translates to:
  /// **'录满 {seconds} 秒了'**
  String conversationVoiceFull(int seconds);

  /// The phone ended the recording, because a call came in for example. The user can still send it.
  ///
  /// In zh, this message translates to:
  /// **'录音断了，前面录的还在'**
  String get conversationVoiceBrokenOff;

  /// Title of a dialog, when the user wants to record a voice message.
  ///
  /// In zh, this message translates to:
  /// **'U社 还不能使用麦克风'**
  String get conversationMicrophoneNotAllowed;

  /// Below conversationMicrophoneNotAllowed, above a button that opens the settings.
  ///
  /// In zh, this message translates to:
  /// **'录语音要用麦克风，请在手机的设置里允许。录下来的，发送之前只在这台手机里。'**
  String get conversationMicrophoneNotAllowedText;

  /// When the user wants to record a voice message.
  ///
  /// In zh, this message translates to:
  /// **'这台手机没有能用的麦克风'**
  String get conversationMicrophoneMissing;

  /// When the user wants to record a voice message.
  ///
  /// In zh, this message translates to:
  /// **'麦克风打不开。可能有别的 App 正在用它，比如正在通话。等它用完再试一次。'**
  String get conversationMicrophoneBusy;

  /// Button beside the field for writing, a plus sign: what the user can send besides text.
  ///
  /// In zh, this message translates to:
  /// **'图片和文件'**
  String get conversationAttach;

  /// Button that lets the user choose pictures to send, below a picture of one. Short.
  ///
  /// In zh, this message translates to:
  /// **'图片'**
  String get conversationPictures;

  /// Button that lets the user choose a file to send, below a picture of one. Short.
  ///
  /// In zh, this message translates to:
  /// **'文件'**
  String get conversationFiles;

  /// For screen readers, while the phone copies what the user chose to send.
  ///
  /// In zh, this message translates to:
  /// **'正在读取'**
  String get conversationReading;

  /// How a file would travel in a private chat, and how large it may be. The limit is none where there is none.
  ///
  /// In zh, this message translates to:
  /// **'文件现在直接发到对方的手机{limit, select, none{，大小不限} other{，最大 {limit}}}。'**
  String conversationRouteDirect(String limit);

  /// How a file would travel in a private chat, and how large it may be: the smaller one of the limits of both sides. The limit is none where there is none.
  ///
  /// In zh, this message translates to:
  /// **'文件现在经中继发送{limit, select, none{} other{，最大 {limit}}}。'**
  String conversationRouteRelayed(String limit);

  /// How a file would travel, and how large it may be. The limit is none where the app does not know it.
  ///
  /// In zh, this message translates to:
  /// **'文件经服务器发送{limit, select, none{} other{，最大 {limit}}}。'**
  String conversationRouteServer(String limit);

  /// Why no file can go in a private chat now, before the user chooses one and in place of an error.
  ///
  /// In zh, this message translates to:
  /// **'现在只能经中继连上对方，而中继只转发消息，不转发文件。'**
  String get conversationRouteNoFiles;

  /// How a file would travel in a private chat: not yet.
  ///
  /// In zh, this message translates to:
  /// **'现在连不上对方的手机，文件等连上以后再发。'**
  String get conversationRouteWaits;

  /// Asked before a file goes.
  ///
  /// In zh, this message translates to:
  /// **'发送“{name}”？'**
  String conversationFileSend(String name);

  /// Below conversationFileSend, for a photo or a video from which the app cannot take out where it was taken.
  ///
  /// In zh, this message translates to:
  /// **'照片和视频里常常写着拍摄的地点和时间。这个文件里的，App 去不掉，收到的人看得到。'**
  String get conversationFileAsItIs;

  /// Button that agrees to conversationFileSend after conversationFileAsItIs.
  ///
  /// In zh, this message translates to:
  /// **'原样发送'**
  String get conversationFileSendAsItIs;

  /// Title of the page with the pictures that the user chose to send.
  ///
  /// In zh, this message translates to:
  /// **'发送图片'**
  String get conversationPicturesTitle;

  /// For screen readers: one of the pictures that the user chose to send.
  ///
  /// In zh, this message translates to:
  /// **'第 {number} 张，共 {count} 张，{size}'**
  String conversationPictureOf(int number, int count, String size);

  /// On a picture that is too large to send as the original. Very short.
  ///
  /// In zh, this message translates to:
  /// **'太大'**
  String get conversationPictureTooLarge;

  /// Button on one of the pictures that the user chose to send.
  ///
  /// In zh, this message translates to:
  /// **'去掉第 {number} 张'**
  String conversationPictureLeaveOut(int number);

  /// Above the pictures that the user chose to send.
  ///
  /// In zh, this message translates to:
  /// **'有 {count} 张读不出来，没有放进来。{count, plural, =1{它} other{它们}}可能还在网盘里，连上网以后再选一次。'**
  String conversationPicturesUnreadable(int count);

  /// Above the pictures that the user chose to send.
  ///
  /// In zh, this message translates to:
  /// **'一次最多发 {max} 张，多选的 {count} 张没有放进来。'**
  String conversationPicturesTooMany(int max, int count);

  /// Switch: the pictures go as they are, instead of smaller versions.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, other{发送原图}}'**
  String conversationOriginal(int count);

  /// Below conversationOriginal.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, =1{原图 {size}} other{原图一共 {size}}}。不开的话，发的是压缩过的，更快，也更省流量。'**
  String conversationOriginalText(int count, String size);

  /// Below the switch conversationOriginal.
  ///
  /// In zh, this message translates to:
  /// **'不管发哪一种，拍摄的地点和相机的信息都会去掉。'**
  String get conversationOriginalEither;

  /// Above the button that sends the pictures, which does nothing then.
  ///
  /// In zh, this message translates to:
  /// **'有 {count} 张超过 {limit}，发不了原图。关掉“发送原图”，或者去掉{count, plural, =1{它} other{它们}}。'**
  String conversationPicturesTooLarge(int count, String limit);

  /// Why sending stopped. The count is how many are left.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, =1{这张图片读不出来，发不了。} other{第 1 张图片读不出来，发不了。去掉它，再发别的。}}'**
  String conversationPicturesBroken(int count);

  /// Button that sends the pictures.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, =1{发送} other{发送 {count} 张}}'**
  String conversationPicturesSend(int count);

  /// Button that deletes the character before the cursor.
  ///
  /// In zh, this message translates to:
  /// **'退格'**
  String get conversationBackspace;

  /// Name of a group of emoji.
  ///
  /// In zh, this message translates to:
  /// **'表情和手势'**
  String get conversationEmojiFaces;

  /// Name of a group of emoji.
  ///
  /// In zh, this message translates to:
  /// **'动物和自然'**
  String get conversationEmojiNature;

  /// Name of a group of emoji.
  ///
  /// In zh, this message translates to:
  /// **'食物和饮料'**
  String get conversationEmojiFood;

  /// Name of a group of emoji.
  ///
  /// In zh, this message translates to:
  /// **'活动和出行'**
  String get conversationEmojiActivity;

  /// Name of a group of emoji.
  ///
  /// In zh, this message translates to:
  /// **'物品'**
  String get conversationEmojiObjects;

  /// Name of a group of emoji.
  ///
  /// In zh, this message translates to:
  /// **'符号'**
  String get conversationEmojiSymbols;

  /// Above the field for writing, when the text is too long to send.
  ///
  /// In zh, this message translates to:
  /// **'最多 {max} 个字，现在多了 {over} 个。'**
  String conversationTooLong(int max, int over);

  /// Above the field for writing, when the text mentions too many people to send.
  ///
  /// In zh, this message translates to:
  /// **'最多提醒 {max} 个人，现在多了 {over} 个。'**
  String conversationTooMany(int max, int over);

  /// What a message calls all members of a channel when it mentions them, after an @.
  ///
  /// In zh, this message translates to:
  /// **'所有人'**
  String get conversationEveryone;

  /// Tick above the field for writing an announcement: the text begins with an @ and “conversationEveryone” then.
  ///
  /// In zh, this message translates to:
  /// **'提醒全体成员'**
  String get conversationMentionEveryone;

  /// Below “conversationMentionEveryone” once it is ticked.
  ///
  /// In zh, this message translates to:
  /// **'社群端到端加密，设了免打扰的人不会收到提醒。'**
  String get conversationMentionMuted;

  /// Above the field for writing: whose message the user answers.
  ///
  /// In zh, this message translates to:
  /// **'回复 {name}'**
  String conversationReplyTo(String name);

  /// Above the field for writing: the user answers an own message.
  ///
  /// In zh, this message translates to:
  /// **'回复自己'**
  String get conversationReplyToSelf;

  /// Above the field for writing: the user answers a message that is not loaded.
  ///
  /// In zh, this message translates to:
  /// **'回复一条消息'**
  String get conversationReplyToUnknown;

  /// Button that stops answering a message; what the user wrote stays.
  ///
  /// In zh, this message translates to:
  /// **'不引用'**
  String get conversationReplyCancel;

  /// In place of the user’s own name, above a quoted message.
  ///
  /// In zh, this message translates to:
  /// **'我'**
  String get conversationMe;

  /// In place of the name of the other one in a private chat who has none.
  ///
  /// In zh, this message translates to:
  /// **'对方'**
  String get conversationPeer;

  /// Entry of the menu of a message.
  ///
  /// In zh, this message translates to:
  /// **'复制'**
  String get conversationCopy;

  /// Entry of the menu of a message: answer it.
  ///
  /// In zh, this message translates to:
  /// **'引用'**
  String get conversationQuote;

  /// What the user can do with a message: send its content on to another private chat or channel. Also the title of the page where they choose where to, and the button that sends it.
  ///
  /// In zh, this message translates to:
  /// **'转发'**
  String get conversationForward;

  /// Opens the file of a message in the app that the phone has for it. In the menu, and beside a file.
  ///
  /// In zh, this message translates to:
  /// **'用别的 App 打开'**
  String get conversationOpen;

  /// Lets the user keep a copy of a file outside of the app, in the dialog of the phone. In the menu, beside a group file and on a button.
  ///
  /// In zh, this message translates to:
  /// **'另存到手机'**
  String get conversationSave;

  /// Shown for a moment after conversationSave.
  ///
  /// In zh, this message translates to:
  /// **'已经另存到手机'**
  String get conversationSaved;

  /// Title of the question after conversationOpen when nothing on the phone opens the file.
  ///
  /// In zh, this message translates to:
  /// **'没有能打开它的 App'**
  String get conversationOpensNowhere;

  /// Explains conversationOpensNowhere. The button is conversationSave.
  ///
  /// In zh, this message translates to:
  /// **'手机上没有能打开这个文件的 App。可以先另存到手机，装好以后再打开。'**
  String get conversationOpensNowhereText;

  /// Adds a picture to the photos on the phone. In the menu, and on the page that shows the picture.
  ///
  /// In zh, this message translates to:
  /// **'存进相册'**
  String get conversationToPhotos;

  /// Shown for a moment after conversationToPhotos.
  ///
  /// In zh, this message translates to:
  /// **'已经存进相册'**
  String get conversationInPhotos;

  /// Name of a picture in the photos on the phone, for one that came without a name. The time is when it was sent.
  ///
  /// In zh, this message translates to:
  /// **'U社 {time}'**
  String conversationPhotoName(String time);

  /// Title of the message when conversationToPhotos did not work.
  ///
  /// In zh, this message translates to:
  /// **'没有存进相册'**
  String get conversationNotInPhotos;

  /// Explains conversationNotInPhotos when the user has not given the permission. The button opens the settings.
  ///
  /// In zh, this message translates to:
  /// **'手机不让 U社往相册里加图片。在手机的设置里允许以后，再存一次。'**
  String get conversationPhotosClosed;

  /// Explains conversationNotInPhotos when the phone cannot read the picture.
  ///
  /// In zh, this message translates to:
  /// **'手机认不出这张图片的格式。'**
  String get conversationPhotoUnknown;

  /// Entry of the menu of an own message, and the button that confirms it.
  ///
  /// In zh, this message translates to:
  /// **'撤回'**
  String get conversationRecall;

  /// Asks for confirmation.
  ///
  /// In zh, this message translates to:
  /// **'撤回这条消息？'**
  String get conversationRecallTitle;

  /// Below conversationRecallTitle.
  ///
  /// In zh, this message translates to:
  /// **'官方 App 会把它从大家的手机上去掉。看过的人可能已经记住或者保存了。'**
  String get conversationRecallText;

  /// Entry of the menu of a message for the owner and admins, and the button that confirms it.
  ///
  /// In zh, this message translates to:
  /// **'删除'**
  String get conversationDelete;

  /// Asks for confirmation.
  ///
  /// In zh, this message translates to:
  /// **'为所有人删除这条消息？'**
  String get conversationDeleteTitle;

  /// What screen readers say that a long press on a message shows.
  ///
  /// In zh, this message translates to:
  /// **'消息的操作'**
  String get conversationMenu;

  /// Button at the end of the list.
  ///
  /// In zh, this message translates to:
  /// **'回到最新消息'**
  String get conversationToEnd;

  /// What screen readers say for the button at the end of the list, which counts what the user has not read.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条未读，回到最新消息'**
  String conversationToEndUnread(int count);

  /// Button beside the list, while somebody mentioned the user.
  ///
  /// In zh, this message translates to:
  /// **'去看提到你的消息'**
  String get conversationToMention;

  /// Shown for a moment after a tap on a quote.
  ///
  /// In zh, this message translates to:
  /// **'找不到这条消息了'**
  String get conversationMessageGone;

  /// Shown for a moment when the user chooses something from the menu of a message that went while the menu was open, and on the page with all of a long one that went.
  ///
  /// In zh, this message translates to:
  /// **'这条消息已经被撤回或者删除了'**
  String get conversationGoneMeanwhile;

  /// Shown for a moment after a tap on a quote, on a phone that is not logged in any more: nothing comes to it.
  ///
  /// In zh, this message translates to:
  /// **'这条消息不在这台手机上'**
  String get conversationPhoneNoMessage;

  /// Shown for a moment after a tap on a quote in a conversation of a backup file.
  ///
  /// In zh, this message translates to:
  /// **'备份文件里没有这条消息'**
  String get conversationArchiveNoMessage;

  /// In place of the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'只有群主和管理员能在这个频道发言'**
  String get conversationAdminsOnly;

  /// In place of the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'已经全员禁言，只有群主和管理员能发言'**
  String get conversationMutedAll;

  /// In place of the field for writing, while the operator of the server is closing the community. Above the messages stands when it is dissolved.
  ///
  /// In zh, this message translates to:
  /// **'社群正在关闭，不能再发言'**
  String get conversationCommunityClosing;

  /// In place of the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'你被禁言了，{time} 之后可以发言'**
  String conversationMuted(String time);

  /// In place of the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'你不在这个频道里，不能发言'**
  String get conversationNotInChannel;

  /// In place of the field for writing while the account can only be read on this phone.
  ///
  /// In zh, this message translates to:
  /// **'这台手机现在只能查看，不能发送。'**
  String get conversationReadOnly;

  /// In place of the field for writing while the operator of the user's server has suspended the account. What others write still comes.
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者暂停了你的账号，现在不能发送。'**
  String get conversationSuspended;

  /// In place of the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'这是备份文件里的会话，只能查看。'**
  String get conversationArchive;

  /// In place of the field for writing.
  ///
  /// In zh, this message translates to:
  /// **'现在不能在这里发消息。'**
  String get conversationClosed;

  /// Title of a page for testers, which measures how smoothly a long conversation scrolls.
  ///
  /// In zh, this message translates to:
  /// **'长列表测试'**
  String get conversationScrollTest;

  /// Explains conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'App 会自己滚动一段有 {count} 条消息的会话，量出每一帧要多久。大约 {minutes} 分钟。消息都是编造的。'**
  String conversationScrollTestText(String count, int minutes);

  /// What to prepare for conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'开始之前，请把手机自动锁屏的时间调到 5 分钟以上，并且关掉省电模式。滚动的时候不要切到别的 App。'**
  String get conversationScrollTestBefore;

  /// Warning on the page of conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'这是调试用的版本，比正式的版本慢很多，量出来的数不能算。'**
  String get conversationScrollTestDebug;

  /// Button that starts conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'开始'**
  String get conversationScrollTestStart;

  /// Button that stops conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'停止'**
  String get conversationScrollTestStop;

  /// Button that starts conversationScrollTest once more.
  ///
  /// In zh, this message translates to:
  /// **'再测一次'**
  String get conversationScrollTestAgain;

  /// Button that copies the numbers of conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'复制结果'**
  String get conversationScrollTestCopy;

  /// The result of conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'通过'**
  String get conversationScrollTestPassed;

  /// Below conversationScrollTestPassed.
  ///
  /// In zh, this message translates to:
  /// **'超时的帧占 {share}，没有超过 {limit}。'**
  String conversationScrollTestPassedText(String share, String limit);

  /// The result of conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'没有通过'**
  String get conversationScrollTestFailed;

  /// Below conversationScrollTestFailed.
  ///
  /// In zh, this message translates to:
  /// **'超时的帧占 {share}，超过了 {limit}。'**
  String conversationScrollTestFailedText(String share, String limit);

  /// In place of the result of conversationScrollTest.
  ///
  /// In zh, this message translates to:
  /// **'没有测完'**
  String get conversationScrollTestUnfinished;

  /// Below conversationScrollTestUnfinished.
  ///
  /// In zh, this message translates to:
  /// **'中途停下了，所以没有结果。'**
  String get conversationScrollTestUnfinishedText;

  /// How many frames conversationScrollTest measured.
  ///
  /// In zh, this message translates to:
  /// **'帧数'**
  String get conversationScrollTestFrames;

  /// How many frames were late.
  ///
  /// In zh, this message translates to:
  /// **'超过 {milliseconds} 毫秒的帧'**
  String conversationScrollTestLate(String milliseconds);

  /// How long it takes; conversationScrollTestSpread is the value.
  ///
  /// In zh, this message translates to:
  /// **'准备一帧'**
  String get conversationScrollTestPrepare;

  /// How long it takes; conversationScrollTestSpread is the value.
  ///
  /// In zh, this message translates to:
  /// **'画出一帧'**
  String get conversationScrollTestDraw;

  /// How long the frames took.
  ///
  /// In zh, this message translates to:
  /// **'一半在 {median} 毫秒以内，99% 在 {p99} 毫秒以内，最长 {worst} 毫秒'**
  String conversationScrollTestSpread(String median, String p99, String worst);

  /// conversationScrollTestHertz is the value.
  ///
  /// In zh, this message translates to:
  /// **'屏幕刷新率'**
  String get conversationScrollTestScreen;

  /// How often the screen shows a new frame.
  ///
  /// In zh, this message translates to:
  /// **'{rate} Hz'**
  String conversationScrollTestHertz(int rate);

  /// How long conversationScrollTest took.
  ///
  /// In zh, this message translates to:
  /// **'用时'**
  String get conversationScrollTestTime;

  /// How long conversationScrollTest took.
  ///
  /// In zh, this message translates to:
  /// **'{seconds} 秒'**
  String conversationScrollTestSeconds(int seconds);

  /// conversationScrollTestMemoryText is the value.
  ///
  /// In zh, this message translates to:
  /// **'占用的内存'**
  String get conversationScrollTestMemory;

  /// How much memory the app used.
  ///
  /// In zh, this message translates to:
  /// **'开始 {before}，最高 {most}，结束 {after}'**
  String conversationScrollTestMemoryText(
    String before,
    String most,
    String after,
  );
}

class _ConversationLocalizationsDelegate
    extends LocalizationsDelegate<ConversationLocalizations> {
  const _ConversationLocalizationsDelegate();

  @override
  Future<ConversationLocalizations> load(Locale locale) {
    return SynchronousFuture<ConversationLocalizations>(
      lookupConversationLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_ConversationLocalizationsDelegate old) => false;
}

ConversationLocalizations lookupConversationLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return ConversationLocalizationsEn();
    case 'zh':
      return ConversationLocalizationsZh();
  }

  throw FlutterError(
    'ConversationLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
