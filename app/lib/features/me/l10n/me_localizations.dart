// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'me_localizations_en.dart';
import 'me_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of MeLocalizations
/// returned by `MeLocalizations.of(context)`.
///
/// Applications need to include `MeLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/me_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: MeLocalizations.localizationsDelegates,
///   supportedLocales: MeLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the MeLocalizations.supportedLocales
/// property.
abstract class MeLocalizations {
  MeLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static MeLocalizations of(BuildContext context) {
    return Localizations.of<MeLocalizations>(context, MeLocalizations)!;
  }

  static const LocalizationsDelegate<MeLocalizations> delegate =
      _MeLocalizationsDelegate();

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

  /// Label of the Me tab in the bottom navigation bar.
  ///
  /// In zh, this message translates to:
  /// **'我的'**
  String get meTab;

  /// Title of the Me page.
  ///
  /// In zh, this message translates to:
  /// **'我的'**
  String get meTitle;

  /// Where the name of the account stands while it has none
  ///
  /// In zh, this message translates to:
  /// **'没有名字'**
  String get meNoName;

  /// Below the name of the account: the server it is on
  ///
  /// In zh, this message translates to:
  /// **'账号在 {server}'**
  String meOnServer(String server);

  /// Opens the page with the QR code of the account; also its title
  ///
  /// In zh, this message translates to:
  /// **'我的二维码'**
  String get meCode;

  /// Title of a section
  ///
  /// In zh, this message translates to:
  /// **'设置'**
  String get meSettings;

  /// Opens the settings of private chats and who can reach the user; also the title of that page
  ///
  /// In zh, this message translates to:
  /// **'私聊和隐私'**
  String get mePrivacy;

  /// Opens the settings of the notifications; also the title of that page
  ///
  /// In zh, this message translates to:
  /// **'通知'**
  String get meNotifications;

  /// Opens the choice of the language of the app; also the title of that page
  ///
  /// In zh, this message translates to:
  /// **'语言'**
  String get meLanguage;

  /// Opens what the app knows about the server of the account; also the title of that page
  ///
  /// In zh, this message translates to:
  /// **'服务器信息'**
  String get meServer;

  /// What screen readers say for the number of new announcements
  ///
  /// In zh, this message translates to:
  /// **'{count} 条没看过'**
  String meUnreadAnnouncements(int count);

  /// Opens the version of the app and its licences; also the title of that page
  ///
  /// In zh, this message translates to:
  /// **'关于 U社'**
  String get meAbout;

  /// Title of the page with the name and the ID of the account
  ///
  /// In zh, this message translates to:
  /// **'个人资料'**
  String get meProfile;

  /// Label of the name of the account
  ///
  /// In zh, this message translates to:
  /// **'名字'**
  String get meName;

  /// Under the name and the picture of the account: who sees them
  ///
  /// In zh, this message translates to:
  /// **'知道你账号的人都看得到名字和头像。在每个社群里可以另外用别的名字。'**
  String get meNameWho;

  /// The same as meNameWho, for a key identity, which has neither at first
  ///
  /// In zh, this message translates to:
  /// **'密钥身份一开始没有名字和头像。填了名字、放了头像，知道你账号的人就都看得到。在每个社群里可以另外用别的名字。'**
  String get meNameKeyIdentity;

  /// Heading of the page where the user changes the name
  ///
  /// In zh, this message translates to:
  /// **'你的名字'**
  String get meNameHeading;

  /// Below the field for the name
  ///
  /// In zh, this message translates to:
  /// **'最多 64 个字，也可以不填。'**
  String get meNameHelper;

  /// Below the field for the name
  ///
  /// In zh, this message translates to:
  /// **'太长了，最多 64 个字。'**
  String get meNameTooLong;

  /// Button
  ///
  /// In zh, this message translates to:
  /// **'保存'**
  String get meSave;

  /// Label of the ID of the account
  ///
  /// In zh, this message translates to:
  /// **'账号 ID'**
  String get meAccountId;

  /// Below the ID of the account
  ///
  /// In zh, this message translates to:
  /// **'注册时自动生成，不能改。让别人找到你，用二维码或者链接更方便。'**
  String get meAccountIdText;

  /// Below the QR code of the account
  ///
  /// In zh, this message translates to:
  /// **'让对方用 U社 扫一扫，就能向你发起私聊。面对面扫，还能核对是不是你本人。'**
  String get meCodeHint;

  /// Button: copies the link of the account
  ///
  /// In zh, this message translates to:
  /// **'复制链接'**
  String get meCodeCopy;

  /// Below that button
  ///
  /// In zh, this message translates to:
  /// **'不在一起时，把链接发给对方。拿到链接的人只能向你发请求，你接受了才能聊。'**
  String get meCodeLink;

  /// In place of the QR code while the account has no encryption identity yet
  ///
  /// In zh, this message translates to:
  /// **'还在为这个账号准备加密，连上服务器就好。好了这里就有二维码和链接。'**
  String get meCodeNotReady;

  /// In place of the QR code while this phone does not hold the encryption identity of the account
  ///
  /// In zh, this message translates to:
  /// **'这台手机上还没有这个账号的加密密钥，所以现在没有二维码。'**
  String get meCodeNotHeld;

  /// In place of the QR code after somebody else used the key of a key identity
  ///
  /// In zh, this message translates to:
  /// **'你的密钥可能被别人拿到了。换一把新的，才能再给人看二维码。'**
  String get meCodeLeaked;

  /// In place of the QR code after the encryption identity of the account was replaced elsewhere
  ///
  /// In zh, this message translates to:
  /// **'这个账号的加密密钥在别的地方被换过。弄清楚是怎么回事之前，不要让人扫你的二维码。'**
  String get meCodeReplaced;

  /// In place of the QR code while a key identity replaces its key
  ///
  /// In zh, this message translates to:
  /// **'正在更换密钥，换好了这里就有新的二维码。'**
  String get meCodeUnderWay;

  /// “我的二维码”页：手机的安全存储读不出密钥，或者密钥是更新版本的 App 存的。页面顶上的提醒说怎么办
  ///
  /// In zh, this message translates to:
  /// **'这台手机现在读不出这个账号的密钥，所以没有二维码。'**
  String get meCodeUnreadable;

  /// In place of the QR code while the core library renews it
  ///
  /// In zh, this message translates to:
  /// **'正在更新二维码，一会儿就好。'**
  String get meCodeRenewing;

  /// Below the settings of how messages travel
  ///
  /// In zh, this message translates to:
  /// **'对所有私聊有效。哪一段私聊想不一样，在它的私聊信息里单独改。'**
  String get meDeliveryAll;

  /// Title of the settings about who can reach the user
  ///
  /// In zh, this message translates to:
  /// **'谁可以找你'**
  String get meReach;

  /// Switch
  ///
  /// In zh, this message translates to:
  /// **'允许别人叫我上线'**
  String get meNudges;

  /// Below that switch
  ///
  /// In zh, this message translates to:
  /// **'别人找你而你不在线时，可以发来一条提醒，请你打开 App。提醒里没有消息内容，要经过服务器和手机系统的推送。'**
  String get meNudgesText;

  /// Switch
  ///
  /// In zh, this message translates to:
  /// **'同社群的人可以找我私聊'**
  String get meFromCommunities;

  /// Below that switch
  ///
  /// In zh, this message translates to:
  /// **'关掉以后，从社群成员列表发来的私聊请求会自动拒绝，不打扰你。扫了你的二维码或者有你链接的人，照常可以发来请求。'**
  String get meFromCommunitiesText;

  /// Title of the part of the privacy page about what the server has about the user
  ///
  /// In zh, this message translates to:
  /// **'你的资料'**
  String get meYourData;

  /// Row on the privacy page, and title of the page where the user saves what the server has about them as a file
  ///
  /// In zh, this message translates to:
  /// **'服务器上关于你的资料'**
  String get meOwnData;

  /// Below that row
  ///
  /// In zh, this message translates to:
  /// **'自己存一份，不用找运营者要'**
  String get meOwnDataRowText;

  /// Below the title of that page
  ///
  /// In zh, this message translates to:
  /// **'把服务器上关于这个账号的资料存成一个文件。'**
  String get meOwnDataIntro;

  /// Title of a list
  ///
  /// In zh, this message translates to:
  /// **'文件里有什么'**
  String get meOwnDataIn;

  /// First thing in the list
  ///
  /// In zh, this message translates to:
  /// **'你这个账号'**
  String get meOwnDataAccount;

  /// Below that
  ///
  /// In zh, this message translates to:
  /// **'名字和头像，怎样登录，登录着的设备，服务器上的设置'**
  String get meOwnDataAccountText;

  /// Second thing in the list
  ///
  /// In zh, this message translates to:
  /// **'你的私聊和社群'**
  String get meOwnDataPeople;

  /// Below that
  ///
  /// In zh, this message translates to:
  /// **'和谁私聊，在哪些社群里，举报过什么、结果怎样'**
  String get meOwnDataPeopleText;

  /// Third thing in the list
  ///
  /// In zh, this message translates to:
  /// **'你发过的'**
  String get meOwnDataSent;

  /// Below that
  ///
  /// In zh, this message translates to:
  /// **'传过哪些文件，在不加密的社群里发过什么消息'**
  String get meOwnDataSentText;

  /// Last in the list: what the file does not have
  ///
  /// In zh, this message translates to:
  /// **'服务器读不懂的不在里面'**
  String get meOwnDataNot;

  /// Below that. In quotes is backupExport of the backup pages
  ///
  /// In zh, this message translates to:
  /// **'私聊和加密社群里的消息在你的手机上，用“导出备份文件”可以存一份。'**
  String get meOwnDataNotText;

  /// Title of a warning
  ///
  /// In zh, this message translates to:
  /// **'这个文件不加密'**
  String get meOwnDataOpen;

  /// Below that
  ///
  /// In zh, this message translates to:
  /// **'谁打开都看得到你和谁私聊、在哪些社群里。存到只有你打得开的地方。'**
  String get meOwnDataOpenText;

  /// Button
  ///
  /// In zh, this message translates to:
  /// **'存成文件'**
  String get meOwnDataGo;

  /// Name of the file. date is a day such as 2026-12-31
  ///
  /// In zh, this message translates to:
  /// **'U社资料 {date}.json'**
  String meOwnDataName(String date);

  /// What is going on, while there is much of it
  ///
  /// In zh, this message translates to:
  /// **'正在取你的资料'**
  String get meOwnDataComing;

  /// Below that, how much has come. size is such as 3.4 MB. Nobody knows how much there will be.
  ///
  /// In zh, this message translates to:
  /// **'取到了 {size}'**
  String meOwnDataSoFar(String size);

  /// The user has saved the file
  ///
  /// In zh, this message translates to:
  /// **'存好了。放到电脑上，用文本编辑器打开，看得最清楚。每一项是什么，“我的”里的“帮助和联系”写着。'**
  String get meOwnDataSaved;

  /// The server cannot give a copy
  ///
  /// In zh, this message translates to:
  /// **'这台服务器的版本旧，还不能自己存。请写信给它的运营者，要一份。'**
  String get meOwnDataOld;

  /// Title of the choice of what notifications show
  ///
  /// In zh, this message translates to:
  /// **'通知里显示什么'**
  String get meNotificationContent;

  /// Choice
  ///
  /// In zh, this message translates to:
  /// **'只显示私聊或频道的名字'**
  String get meNotificationName;

  /// Choice
  ///
  /// In zh, this message translates to:
  /// **'谁发的，还有消息的开头'**
  String get meNotificationText;

  /// Below that choice
  ///
  /// In zh, this message translates to:
  /// **'锁屏上也是这样显示。不管选哪一种，推送里都没有消息内容：手机收到信号以后，自己取来消息再显示。'**
  String get meNotificationNote;

  /// Choice: the language of the app is the one of the phone
  ///
  /// In zh, this message translates to:
  /// **'跟随手机'**
  String get meLanguagePhone;

  /// Choice: Chinese, in Chinese in every language
  ///
  /// In zh, this message translates to:
  /// **'简体中文'**
  String get meLanguageChinese;

  /// Choice: English, in English in every language
  ///
  /// In zh, this message translates to:
  /// **'English'**
  String get meLanguageEnglish;

  /// Label of the name of the server
  ///
  /// In zh, this message translates to:
  /// **'服务器名称'**
  String get meServerName;

  /// Title of what an account and a community can have on the server
  ///
  /// In zh, this message translates to:
  /// **'额度'**
  String get meServerLimits;

  /// How many communities one account can own
  ///
  /// In zh, this message translates to:
  /// **'你能建的社群'**
  String get meServerOwned;

  /// How many communities one account can be in
  ///
  /// In zh, this message translates to:
  /// **'你能加入的社群'**
  String get meServerJoined;

  /// How many members a community can have
  ///
  /// In zh, this message translates to:
  /// **'每个社群的成员'**
  String get meServerMembers;

  /// How many channels a community can have
  ///
  /// In zh, this message translates to:
  /// **'每个社群的频道'**
  String get meServerChannels;

  /// The largest file that goes through the server
  ///
  /// In zh, this message translates to:
  /// **'经服务器发的文件'**
  String get meServerFile;

  /// The largest file that goes through the relay
  ///
  /// In zh, this message translates to:
  /// **'经中继发的文件'**
  String get meServerRelayFile;

  /// A limit
  ///
  /// In zh, this message translates to:
  /// **'最多 {count} 个'**
  String meServerCount(int count);

  /// A limit
  ///
  /// In zh, this message translates to:
  /// **'最多 {count} 人'**
  String meServerPeople(int count);

  /// A limit
  ///
  /// In zh, this message translates to:
  /// **'最大 {size}'**
  String meServerSize(String size);

  /// Below the limits, for a key identity
  ///
  /// In zh, this message translates to:
  /// **'新的密钥身份头几天的额度会少一些。'**
  String get meServerNewKey;

  /// While the app has not heard from the server yet
  ///
  /// In zh, this message translates to:
  /// **'还没有连上服务器。连上以后，这里显示消息保留多久和各种额度。'**
  String get meServerUnknown;

  /// The version of the core library, on the page about the app
  ///
  /// In zh, this message translates to:
  /// **'核心库 {version}'**
  String meCoreVersion(String version);

  /// On the page about the app
  ///
  /// In zh, this message translates to:
  /// **'U社 是开源的，源代码按 AGPL-3.0 许可公开。'**
  String get meOpenSource;

  /// On the page about the app: opens the web page with the source code. The address is below it
  ///
  /// In zh, this message translates to:
  /// **'源代码'**
  String get meSourceCode;

  /// Opens the licences of the packages in the app
  ///
  /// In zh, this message translates to:
  /// **'用到的开源软件'**
  String get meLicences;

  /// Below the heading of the page that shows new announcements of the operator when the app starts. The words in quotation marks are those of a row on the Me tab
  ///
  /// In zh, this message translates to:
  /// **'{server} 的运营者发来的。以后想再看，在“我的”里的“服务器公告”。'**
  String meNewAnnouncementsIntro(String server);

  /// Button below the new announcements of the operator: closes the page
  ///
  /// In zh, this message translates to:
  /// **'知道了'**
  String get meNewAnnouncementsSeen;

  /// Page about what takes up space on the phone, and the row that opens it
  ///
  /// In zh, this message translates to:
  /// **'存储空间'**
  String get meStorage;

  /// Heading of the notice on the page “Storage” while this phone has too little space left for new messages
  ///
  /// In zh, this message translates to:
  /// **'存储空间不够了'**
  String get meStorageFull;

  /// Below that heading. Clearing is further down on the same page
  ///
  /// In zh, this message translates to:
  /// **'现在收不到新消息，腾出一些地方以后自动接着收。可以在这里清理，也可以删掉手机里别的东西。'**
  String get meStorageFullText;

  /// Heading above what takes up space on this phone, by kind
  ///
  /// In zh, this message translates to:
  /// **'这台手机上'**
  String get meStorageHere;

  /// What the messages take up, without pictures and files
  ///
  /// In zh, this message translates to:
  /// **'聊天记录'**
  String get meStorageMessages;

  /// Below that
  ///
  /// In zh, this message translates to:
  /// **'文字、语音这些。一直留着，不在这里清理。'**
  String get meStorageMessagesText;

  /// What pictures, videos and files take up in all chats
  ///
  /// In zh, this message translates to:
  /// **'图片、视频和文件'**
  String get meStorageFiles;

  /// What copies of what the server has take up
  ///
  /// In zh, this message translates to:
  /// **'缓存'**
  String get meStorageCache;

  /// Below that
  ///
  /// In zh, this message translates to:
  /// **'头像、社群的图片这些，要用时会再取。'**
  String get meStorageCacheText;

  /// The same on a phone that is not logged in to the account any more
  ///
  /// In zh, this message translates to:
  /// **'头像、社群的图片这些，登录以后才会再取。'**
  String get meStorageCacheLoggedOut;

  /// Small button beside the size of the cache: deletes it
  ///
  /// In zh, this message translates to:
  /// **'清掉'**
  String get meStorageClearCache;

  /// Shown for a moment once the cache is deleted
  ///
  /// In zh, this message translates to:
  /// **'缓存清掉了'**
  String get meStorageCacheCleared;

  /// Heading above the chats that have pictures or files on this phone, the one with the most first; a tap on one leads to clearing them
  ///
  /// In zh, this message translates to:
  /// **'按聊天清理'**
  String get meStorageByChat;

  /// The row that leads to clearing the pictures and files of all chats at once
  ///
  /// In zh, this message translates to:
  /// **'所有聊天'**
  String get meStorageAll;

  /// In place of the chats when none has pictures or files on this phone
  ///
  /// In zh, this message translates to:
  /// **'哪个聊天里都没有图片、视频和文件。'**
  String get meStorageNone;

  /// Page that deletes the pictures and files of chats from this phone
  ///
  /// In zh, this message translates to:
  /// **'清理图片和文件'**
  String get meClearHeading;

  /// What that means for one chat; name is that of the person or of the channel
  ///
  /// In zh, this message translates to:
  /// **'“{name}”里的图片和文件会从这台手机上删掉。消息都还在，只是写着文件已经清理。'**
  String meClearIntro(String name);

  /// What that means for all chats
  ///
  /// In zh, this message translates to:
  /// **'所有聊天里的图片和文件会从这台手机上删掉。消息都还在，只是写着文件已经清理。'**
  String get meClearIntroAll;

  /// Box to tick: pictures and videos, with their size below
  ///
  /// In zh, this message translates to:
  /// **'图片和视频'**
  String get meClearPictures;

  /// Box to tick: files other than pictures and videos, with their size below
  ///
  /// In zh, this message translates to:
  /// **'其他文件'**
  String get meClearFiles;

  /// Button: deletes what is ticked, after a question
  ///
  /// In zh, this message translates to:
  /// **'清理 {size}'**
  String meClearGo(String size);

  /// Title of that question
  ///
  /// In zh, this message translates to:
  /// **'清理 {size}？'**
  String meClearSure(String size);

  /// Text of that question
  ///
  /// In zh, this message translates to:
  /// **'服务器上还留着的，以后点开可以再取。两台手机直接传的，和服务器已经删掉的，清理以后就没有了，要留的先存到别的地方。还没有发出去的会留着。'**
  String get meClearSureText;

  /// The same on a phone that is not logged in to the account any more, when the user can log in again
  ///
  /// In zh, this message translates to:
  /// **'账号在这台手机上没有登录。清理掉的，要重新登录才能再取，而且只有服务器上还留着的取得回来。别的就没有了，要留的先存到别的地方。'**
  String get meClearSureLoggedOut;

  /// The same when nobody can log in to the account any more: it is deleted, or closed by the operator of the server
  ///
  /// In zh, this message translates to:
  /// **'账号已经没有了，清理掉的再也取不回来。要留的，先存到别的地方。'**
  String get meClearSureGone;

  /// Button of that question: delete them now
  ///
  /// In zh, this message translates to:
  /// **'清理'**
  String get meClearConfirm;

  /// While they are being deleted
  ///
  /// In zh, this message translates to:
  /// **'正在清理'**
  String get meClearing;

  /// How far that is
  ///
  /// In zh, this message translates to:
  /// **'{done} / {total} 个文件'**
  String meClearingFiles(int done, int total);

  /// Button that stops it
  ///
  /// In zh, this message translates to:
  /// **'停下'**
  String get meClearStop;

  /// Shown for a moment once they are deleted
  ///
  /// In zh, this message translates to:
  /// **'清理好了'**
  String get meCleared;

  /// Row for the picture of the account
  ///
  /// In zh, this message translates to:
  /// **'头像'**
  String get mePicture;

  /// Value of mePicture
  ///
  /// In zh, this message translates to:
  /// **'没有'**
  String get meNoPicture;

  /// Choice after mePicture: another picture
  ///
  /// In zh, this message translates to:
  /// **'换一张'**
  String get mePictureNew;

  /// Choice after mePicture: no picture any more
  ///
  /// In zh, this message translates to:
  /// **'去掉头像'**
  String get mePictureRemove;

  /// Why the picture was not set: the account has no space left for files on its server
  ///
  /// In zh, this message translates to:
  /// **'账号在服务器上的文件空间用完了，头像传不上去。'**
  String get mePictureQuota;

  /// Why the picture was not set: the server, or the app itself, cannot use this one
  ///
  /// In zh, this message translates to:
  /// **'这张图片用不了，换一张试试。'**
  String get mePictureUnsupported;

  /// Title of the choice of how notifications of new messages reach the phone while the app is closed
  ///
  /// In zh, this message translates to:
  /// **'提醒怎样到这台手机'**
  String get meNoticeWays;

  /// Choice: the app takes the first way that works
  ///
  /// In zh, this message translates to:
  /// **'由 App 决定'**
  String get meNoticeAuto;

  /// Below that choice
  ///
  /// In zh, this message translates to:
  /// **'先用 Google 的推送，用不了再用 UnifiedPush。'**
  String get meNoticeAutoText;

  /// Choice: Google's push service
  ///
  /// In zh, this message translates to:
  /// **'Google 的推送'**
  String get meNoticeGoogle;

  /// Below that choice, which cannot be made
  ///
  /// In zh, this message translates to:
  /// **'这台手机没有 Google 服务。'**
  String get meNoticeGoogleMissing;

  /// Choice: UnifiedPush, the name of an open standard for push notifications without Google. A distributor is the app that receives them for the others
  ///
  /// In zh, this message translates to:
  /// **'UnifiedPush'**
  String get meNoticeUnifiedPush;

  /// Below that choice
  ///
  /// In zh, this message translates to:
  /// **'由手机上装的分发应用代收。'**
  String get meNoticeUnifiedPushText;

  /// Below that choice, which cannot be made. ntfy and Sunup are names of apps
  ///
  /// In zh, this message translates to:
  /// **'要先装一个分发应用，例如 ntfy 或者 Sunup。'**
  String get meNoticeUnifiedPushMissing;

  /// Choice: the app itself stays connected to the server
  ///
  /// In zh, this message translates to:
  /// **'App 自己保持连接'**
  String get meNoticeOwn;

  /// Below that choice
  ///
  /// In zh, this message translates to:
  /// **'费电多一些，手机的通知栏里一直有一条通知。'**
  String get meNoticeOwnText;

  /// Below the choice of how notifications come
  ///
  /// In zh, this message translates to:
  /// **'现在用的是 Google 的推送。Google 只知道什么时候有提醒，看不到是谁发的、说了什么。'**
  String get meNoticeNowGoogle;

  /// Below the choice of how notifications come; service is the host of the push service, such as ntfy.sh
  ///
  /// In zh, this message translates to:
  /// **'现在用的是 UnifiedPush，推送服务是 {service}。它只知道什么时候有提醒，看不到是谁发的、说了什么。'**
  String meNoticeNowUnifiedPush(String service);

  /// Below the choice of how notifications come
  ///
  /// In zh, this message translates to:
  /// **'现在由 App 自己连着你的服务器，不经过别的推送服务。'**
  String get meNoticeNowOwn;

  /// Below the choice of how notifications come: the server does not know the phone yet
  ///
  /// In zh, this message translates to:
  /// **'正在你的服务器上登记这台手机，登记好了才收得到提醒。'**
  String get meNoticeRegistering;

  /// Title of a notice in the notification settings
  ///
  /// In zh, this message translates to:
  /// **'手机没有允许 App 显示通知'**
  String get meNoticeNotAllowed;

  /// Below that title, above a button that opens the settings of the phone
  ///
  /// In zh, this message translates to:
  /// **'来了新消息，手机不会提醒你。在手机的设置里可以打开。'**
  String get meNoticeNotAllowedText;

  /// Title of a notice in the notification settings
  ///
  /// In zh, this message translates to:
  /// **'App 没有打开时，收不到提醒'**
  String get meNoticeNone;

  /// Below that title, above the button meNoticeUseOwn, which an iPhone does not have. way: what the user has chosen, with Gone when the phone has it no more; apple on an iPhone
  ///
  /// In zh, this message translates to:
  /// **'{way, select, google{Google 的推送现在用不了。可以换一种，或者让 App 自己保持连接，费电会多一些。} googleGone{这台手机上已经没有 Google 服务，Google 的推送用不了。可以换一种，或者让 App 自己保持连接，费电会多一些。} unifiedPush{手机上的分发应用没有给出地址，UnifiedPush 现在用不了。可以换一种，或者让 App 自己保持连接，费电会多一些。} unifiedPushGone{手机上已经没有分发应用，UnifiedPush 用不了。可以换一种，或者让 App 自己保持连接，费电会多一些。} apple{从这个网络连不上 Apple 的推送服务。换一个网络，再回到 App，它会再试一次。} other{Google 的推送和 UnifiedPush 现在都用不了。可以让 App 自己保持连接，费电会多一些。}}'**
  String meNoticeNoService(String way);

  /// Below the title meNoticeNone, above the button meNoticeUseOwn; services is a list of hosts
  ///
  /// In zh, this message translates to:
  /// **'手机上的分发应用用的推送服务，这个 App 不支持。支持的有 {services}。可以换一个分发应用，或者让 App 自己保持连接，费电会多一些。'**
  String meNoticeNotSupported(String services);

  /// Button
  ///
  /// In zh, this message translates to:
  /// **'让 App 自己保持连接'**
  String get meNoticeUseOwn;

  /// Title above two things to do so that the app can stay connected
  ///
  /// In zh, this message translates to:
  /// **'再做两件事，提醒才来得及时'**
  String get meNoticeSteps;

  /// The first of the two things: the user takes the app out of the battery optimisation of the phone
  ///
  /// In zh, this message translates to:
  /// **'让 App 在手机休眠时也能运行'**
  String get meNoticeBattery;

  /// Below that
  ///
  /// In zh, this message translates to:
  /// **'点一下，手机会问你是不是允许。'**
  String get meNoticeBatteryText;

  /// In place of the text below that, once the user has allowed it
  ///
  /// In zh, this message translates to:
  /// **'已经允许了。'**
  String get meNoticeBatteryDone;

  /// The second of the two things, and what helps with the other ways: switches that the makers of phones have added. names: what they are called there; launch on phones of Huawei and Honor, start on those of Xiaomi, OPPO and vivo, sleep on those of Samsung, other on those that we know nothing of
  ///
  /// In zh, this message translates to:
  /// **'{names, select, launch{允许 App 自启动、在后台活动} start{允许 App 自启动} sleep{把 App 加进从不休眠的应用} other{打开“自启动”和“后台运行”}}'**
  String meNoticeBackground(String names);

  /// Below that; a tap opens that page of the phone's settings, or the one about the app where it cannot be opened. names: as in the title
  ///
  /// In zh, this message translates to:
  /// **'{names, select, launch{在手机的“应用启动管理”里，关掉 U社 的“自动管理”，再把出来的三项都打开。} start{在手机的自启动设置里找到 U社，打开它的开关。} sleep{在手机的设置里点加号，选 U社。} other{有的手机另外有这样的开关，名字不完全一样，多半在手机设置里这个 App 的页面上。没有的不用管。}}'**
  String meNoticeBackgroundText(String names);

  /// Title above meNoticeBackground, where notifications come in another way than the app's own connection
  ///
  /// In zh, this message translates to:
  /// **'提醒来得晚，或者没有来的时候'**
  String get meNoticeLate;

  /// Beside "Notifications" on the Me tab: none come while the app is closed
  ///
  /// In zh, this message translates to:
  /// **'收不到'**
  String get meNoticesMissing;

  /// Beside "Notifications" on the Me tab: the phone may hold them back while it sleeps
  ///
  /// In zh, this message translates to:
  /// **'可能晚到'**
  String get meNoticesLate;
}

class _MeLocalizationsDelegate extends LocalizationsDelegate<MeLocalizations> {
  const _MeLocalizationsDelegate();

  @override
  Future<MeLocalizations> load(Locale locale) {
    return SynchronousFuture<MeLocalizations>(lookupMeLocalizations(locale));
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_MeLocalizationsDelegate old) => false;
}

MeLocalizations lookupMeLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return MeLocalizationsEn();
    case 'zh':
      return MeLocalizationsZh();
  }

  throw FlutterError(
    'MeLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
