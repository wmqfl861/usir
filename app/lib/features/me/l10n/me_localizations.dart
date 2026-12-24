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
  /// **'服务器上还留着的，以后点开可以再取。两台手机直接传的，和服务器已经删掉的，清理以后就没有了。要留的，先存到别的地方。'**
  String get meClearSureText;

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
