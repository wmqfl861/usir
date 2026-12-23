// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'moving_localizations_en.dart';
import 'moving_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of MovingLocalizations
/// returned by `MovingLocalizations.of(context)`.
///
/// Applications need to include `MovingLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/moving_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: MovingLocalizations.localizationsDelegates,
///   supportedLocales: MovingLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the MovingLocalizations.supportedLocales
/// property.
abstract class MovingLocalizations {
  MovingLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static MovingLocalizations of(BuildContext context) {
    return Localizations.of<MovingLocalizations>(context, MovingLocalizations)!;
  }

  static const LocalizationsDelegate<MovingLocalizations> delegate =
      _MovingLocalizationsDelegate();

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

  /// Title of the page where the user brings the messages of the account over to this phone
  ///
  /// In zh, this message translates to:
  /// **'把聊天记录带过来'**
  String get movingTitle;

  /// Below movingTitle, while the account is still in use on another phone
  ///
  /// In zh, this message translates to:
  /// **'账号还在另一台手机上。先把聊天记录带过来，再在这里开始用：那时那台手机会退出登录，就不能再从它那里带了。'**
  String get movingTakeover;

  /// Below movingTitle, right after logging in to an account that is on no other phone
  ///
  /// In zh, this message translates to:
  /// **'账号登录好了，以前的聊天记录还不在这台手机上。'**
  String get movingBack;

  /// Below movingTitle, when this phone has not got the encryption keys of the account
  ///
  /// In zh, this message translates to:
  /// **'这台手机上没有账号的加密密钥，读不了也发不了加密的消息。用下面的一种办法把它带过来。'**
  String get movingNotHeld;

  /// Below movingTitle, when nothing is wrong and the user wants earlier messages
  ///
  /// In zh, this message translates to:
  /// **'把以前的聊天记录带到这台手机上。'**
  String get movingMore;

  /// Title of the list of ways
  ///
  /// In zh, this message translates to:
  /// **'选一种办法'**
  String get movingWays;

  /// Below the ways, while the account is still in use on another phone
  ///
  /// In zh, this message translates to:
  /// **'带过来以前不要关掉 App：关得太久，这次登录会取消。'**
  String get movingTakeoverStay;

  /// Way: open a backup file
  ///
  /// In zh, this message translates to:
  /// **'用备份文件'**
  String get movingFile;

  /// Below movingFile
  ///
  /// In zh, this message translates to:
  /// **'导出以前的聊天记录都在里面。'**
  String get movingFileText;

  /// Below movingFile, while the old phone is still logged in
  ///
  /// In zh, this message translates to:
  /// **'在旧手机的“我的”里导出，再到这里打开。导出以前的聊天记录都在里面。'**
  String get movingFileTakeoverText;

  /// Way: import the backup file that the user has just logged in with
  ///
  /// In zh, this message translates to:
  /// **'导入刚才的备份文件'**
  String get movingFileHere;

  /// Below movingFileHere. date is a date and time.
  ///
  /// In zh, this message translates to:
  /// **'{date} 以前的聊天记录都在里面，不用再输密码。'**
  String movingFileHereText(String date);

  /// Way: get back what the server still has. Also the title of its page
  ///
  /// In zh, this message translates to:
  /// **'从服务器恢复'**
  String get movingServer;

  /// Below movingServer
  ///
  /// In zh, this message translates to:
  /// **'只有服务器还留着的。两台手机直接传的私聊不在服务器上。'**
  String get movingServerText;

  /// Row below the ways: the user can use none of them
  ///
  /// In zh, this message translates to:
  /// **'这些办法都没有了'**
  String get movingNone;

  /// Below movingNone
  ///
  /// In zh, this message translates to:
  /// **'重新设置加密，从现在开始用'**
  String get movingNoneText;

  /// Notice once something came over
  ///
  /// In zh, this message translates to:
  /// **'带过来了。还缺什么的话，再用另一种办法补上。'**
  String get movingCame;

  /// For screen readers, after a way that the user has used: what it brings is here
  ///
  /// In zh, this message translates to:
  /// **'已经带过来'**
  String get movingIsHere;

  /// Button: goes on to the app once the messages are here
  ///
  /// In zh, this message translates to:
  /// **'开始使用'**
  String get movingStart;

  /// Button: ends the takeover without the messages of the other phone
  ///
  /// In zh, this message translates to:
  /// **'不带聊天记录，直接开始用'**
  String get movingWithout;

  /// Title of the question before the takeover ends without the messages
  ///
  /// In zh, this message translates to:
  /// **'不带聊天记录？'**
  String get movingWithoutTitle;

  /// What happens when the takeover ends without the messages
  ///
  /// In zh, this message translates to:
  /// **'那台手机会马上退出登录。它上面的聊天记录留在那里，还能看、能导出，但是不能再直接带到这台手机上。'**
  String get movingWithoutText;

  /// Added to movingWithoutText, or on its own, when this phone has not got the encryption keys either
  ///
  /// In zh, this message translates to:
  /// **'加密密钥也还没有带过来：没有它，这台手机读不了也发不了加密的消息，私聊也不行。'**
  String get movingWithoutKeys;

  /// Button: gives the takeover up
  ///
  /// In zh, this message translates to:
  /// **'取消登录'**
  String get movingCancel;

  /// Title of the question before the takeover is given up after something came over
  ///
  /// In zh, this message translates to:
  /// **'取消登录？'**
  String get movingCancelTitle;

  /// What giving the takeover up does
  ///
  /// In zh, this message translates to:
  /// **'账号留在那台手机上，和原来一样。这台手机以前要是没有它的聊天记录，刚才带过来的会删掉。'**
  String get movingCancelText;

  /// Button: goes on to the app, and brings the messages over another time
  ///
  /// In zh, this message translates to:
  /// **'以后再说'**
  String get movingLater;

  /// Title of the question before the user leaves it for later
  ///
  /// In zh, this message translates to:
  /// **'先不带过来？'**
  String get movingLaterTitle;

  /// Where the user finds it later. page is the title of a page.
  ///
  /// In zh, this message translates to:
  /// **'以后也能做：在“我的”的“{page}”里。'**
  String movingLaterText(String page);

  /// Below the title movingServer: what comes back
  ///
  /// In zh, this message translates to:
  /// **'把服务器还留着的消息取回来：社群里的，和经过服务器的私聊。'**
  String get movingRestoreIntro;

  /// Title of the list of what does not come back
  ///
  /// In zh, this message translates to:
  /// **'这些取不回来'**
  String get movingRestoreNot;

  /// In that list
  ///
  /// In zh, this message translates to:
  /// **'两台手机直接传的消息'**
  String get movingRestoreDirect;

  /// Below movingRestoreDirect
  ///
  /// In zh, this message translates to:
  /// **'它们从来不在服务器上，只有旧手机和备份文件里有。'**
  String get movingRestoreDirectText;

  /// In that list: messages that the server has deleted since
  ///
  /// In zh, this message translates to:
  /// **'放得太久的消息'**
  String get movingRestoreOld;

  /// Below movingRestoreOld
  ///
  /// In zh, this message translates to:
  /// **'服务器到期就删，私聊往往只留几天。'**
  String get movingRestoreOldText;

  /// In that list: which contacts the user has confirmed or checked
  ///
  /// In zh, this message translates to:
  /// **'你确认过哪些联系人'**
  String get movingRestoreContacts;

  /// Below movingRestoreContacts
  ///
  /// In zh, this message translates to:
  /// **'这台手机不知道。以前的私聊会一个一个再问你，当面核对过的要再核对一次。'**
  String get movingRestoreContactsText;

  /// Below movingServer instead of movingRestoreIntro, when the user has a choice of what opens the messages: their old phone, or the recovery key or password
  ///
  /// In zh, this message translates to:
  /// **'把服务器还留着的消息取回来：社群里的，和经过服务器的私聊。它们是加密的，选一种办法打开。'**
  String get movingRestoreLocked;

  /// Notice: the account has neither a recovery key nor a recovery password
  ///
  /// In zh, this message translates to:
  /// **'这个账号没有设过恢复密钥'**
  String get movingRecoveryNone;

  /// Below movingRecoveryNone. hasPhone says whether the old phone is still logged in.
  ///
  /// In zh, this message translates to:
  /// **'{hasPhone, select, true{只能在旧手机上确认，或者用备份文件。} other{只能用备份文件，或者重新设置加密。}}'**
  String movingRecoveryNoneText(String hasPhone);

  /// Button, and the title of the page that it opens: the user enters what they have kept for a new phone. kind is key, password or other, where the app does not know which of the two it is.
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{输入恢复密钥} password{输入恢复密码} other{输入恢复密钥或者恢复密码}}'**
  String movingSecret(String kind);

  /// Below that title: which one it is
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{是设置它的那次，让你抄下来或者存进密码管理器的一长串字符。} password{是你为换手机设的那个密码，不是登录保护口令。} other{是你为换手机留的那一个，不是登录保护口令。}}'**
  String movingSecretText(String kind);

  /// Label of the field on that page
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{恢复密钥} password{恢复密码} other{恢复密钥或者恢复密码}}'**
  String movingSecretField(String kind);

  /// Below the field for the recovery key
  ///
  /// In zh, this message translates to:
  /// **'分大小写，空格可以不输'**
  String get movingSecretKeyHint;

  /// Button: starts restoring
  ///
  /// In zh, this message translates to:
  /// **'开始恢复'**
  String get movingRestoreGo;

  /// Button: asks the old phone
  ///
  /// In zh, this message translates to:
  /// **'用旧手机确认'**
  String get movingOldPhoneGo;

  /// Title while it runs
  ///
  /// In zh, this message translates to:
  /// **'正在从服务器恢复'**
  String get movingRestoring;

  /// Title once it is done
  ///
  /// In zh, this message translates to:
  /// **'恢复好了'**
  String get movingRestored;

  /// Below movingRestored
  ///
  /// In zh, this message translates to:
  /// **'打开聊天和频道时，以前的消息会自己出来。'**
  String get movingRestoredText;

  /// Title of a notice: the server has no keys for earlier messages
  ///
  /// In zh, this message translates to:
  /// **'以前加密的消息打不开'**
  String get movingRestoredLocked;

  /// Below movingRestoredLocked
  ///
  /// In zh, this message translates to:
  /// **'服务器上没有能打开它们的密钥，旧手机或者备份文件里才有。'**
  String get movingRestoredLockedText;

  /// The user has typed something that is no recovery key
  ///
  /// In zh, this message translates to:
  /// **'这不是完整的恢复密钥：少了几个字符，或者有的写错了。'**
  String get movingErrorKeyMalformed;

  /// It is not the recovery key or password that the account has now
  ///
  /// In zh, this message translates to:
  /// **'不对。后来换过恢复密钥或者恢复密码的，要用新的那个。'**
  String get movingErrorSecretWrong;

  /// Error: the server has a recovery key or password for the account, but not the encryption keys that it should open
  ///
  /// In zh, this message translates to:
  /// **'服务器上没有账号的加密密钥，再试一次也没有用。用旧手机或者备份文件。'**
  String get movingErrorIncomplete;

  /// Title of a warning: the server shows other encryption keys for the account than the ones that the recovery key opens
  ///
  /// In zh, this message translates to:
  /// **'服务器上的加密密钥对不上'**
  String get movingErrorMismatch;

  /// Below movingErrorMismatch: the encryption keys that the server gives back are not the ones that the account shows to others now
  ///
  /// In zh, this message translates to:
  /// **'服务器上存着的，和账号现在用的不是同一套。可能有人进了你的账号，重新设置了加密。'**
  String get movingErrorMismatchText;

  /// Button in that warning: leads to what the user should do
  ///
  /// In zh, this message translates to:
  /// **'看看怎么办'**
  String get movingErrorMismatchGo;

  /// Title on the new phone while the old one has not answered
  ///
  /// In zh, this message translates to:
  /// **'到旧手机上确认'**
  String get movingWait;

  /// Below movingWait. strip is the text at the top of the old phone, button the button to tap there.
  ///
  /// In zh, this message translates to:
  /// **'在旧手机上打开 U社，最上面有一行“{strip}”。点它，再点“{button}”。'**
  String movingWaitText(String strip, String button);

  /// Next to a progress bar on the new phone
  ///
  /// In zh, this message translates to:
  /// **'在等旧手机'**
  String get movingWaiting;

  /// Title: there is no other phone that could answer
  ///
  /// In zh, this message translates to:
  /// **'没有找到旧手机'**
  String get movingNoPhone;

  /// Below movingNoPhone
  ///
  /// In zh, this message translates to:
  /// **'账号没有登录在别的手机上，或者那台手机上也没有加密密钥。'**
  String get movingNoPhoneText;

  /// Title above seven emoji on both phones
  ///
  /// In zh, this message translates to:
  /// **'图案和顺序都一样吗？'**
  String get movingCompare;

  /// Below movingCompare
  ///
  /// In zh, this message translates to:
  /// **'把两台手机放在一起看，应该是同样的七个图案。画法可能不同，看下面的名字。'**
  String get movingCompareText;

  /// Button: the emoji are the same
  ///
  /// In zh, this message translates to:
  /// **'一样'**
  String get movingSame;

  /// Button: the emoji are not the same
  ///
  /// In zh, this message translates to:
  /// **'不一样'**
  String get movingDiffers;

  /// Title once the user has said on this phone that they are the same
  ///
  /// In zh, this message translates to:
  /// **'再看另一台手机'**
  String get movingOther;

  /// Below movingOther. button is movingSame.
  ///
  /// In zh, this message translates to:
  /// **'在那台手机上也点“{button}”。'**
  String movingOtherText(String button);

  /// Title on the old phone once the new one has the encryption keys
  ///
  /// In zh, this message translates to:
  /// **'新手机确认好了'**
  String get movingGiven;

  /// Below movingGiven
  ///
  /// In zh, this message translates to:
  /// **'它有加密密钥了，接下来在它上面做。做完之前，这台手机先别退出登录。'**
  String get movingGivenText;

  /// Title: the two phones are through, without a result
  ///
  /// In zh, this message translates to:
  /// **'没有确认成'**
  String get movingEnded;

  /// Below movingEnded
  ///
  /// In zh, this message translates to:
  /// **'有一台手机取消了，或者等得太久。什么都没有变。'**
  String get movingEndedText;

  /// Button: starts it once more
  ///
  /// In zh, this message translates to:
  /// **'再试一次'**
  String get movingAgain;

  /// Title: the user has said that the emoji differ
  ///
  /// In zh, this message translates to:
  /// **'图案不一样，已经停下'**
  String get movingDiffered;

  /// Below movingDiffered
  ///
  /// In zh, this message translates to:
  /// **'可能有人夹在两台手机中间。加密密钥没有交出去。'**
  String get movingDifferedText;

  /// What to do then, on the new phone
  ///
  /// In zh, this message translates to:
  /// **'先别在这个网络里再试。用恢复密钥或者备份文件，或者换一个网络再来。'**
  String get movingDifferedNew;

  /// What to do then, on the old phone
  ///
  /// In zh, this message translates to:
  /// **'要是你没有在登录新手机，就是有人进了你的账号。'**
  String get movingDifferedOld;

  /// Button on the old phone: leads to the devices that are logged in
  ///
  /// In zh, this message translates to:
  /// **'看看是谁在登录'**
  String get movingDifferedGo;

  /// Title of a section
  ///
  /// In zh, this message translates to:
  /// **'换手机'**
  String get movingPhones;

  /// Below that section: what the user does with a new phone
  ///
  /// In zh, this message translates to:
  /// **'要换到另一台手机：在那台手机上登录这个账号，再照它上面说的做。做完之前，这台手机先别退出登录。'**
  String get movingPhonesText;

  /// At the top of every page of the old phone: a new one asks for the encryption keys
  ///
  /// In zh, this message translates to:
  /// **'有一台手机在等你确认'**
  String get movingAskedStrip;

  /// Title of the page that this opens
  ///
  /// In zh, this message translates to:
  /// **'是你在登录新手机吗？'**
  String get movingAsked;

  /// Below movingAsked
  ///
  /// In zh, this message translates to:
  /// **'有一台手机登录了你的账号，请这台手机把加密密钥交给它。交出去以后，它就能看你的全部消息。'**
  String get movingAskedText;

  /// Title of a warning on that page
  ///
  /// In zh, this message translates to:
  /// **'有人叫你这样做？'**
  String get movingAskedCalled;

  /// Below movingAskedCalled. button is movingNotMe.
  ///
  /// In zh, this message translates to:
  /// **'不管他说自己是谁、为了什么事，都点“{button}”：他想看你的全部消息。'**
  String movingAskedCalledText(String button);

  /// What the user agrees to: the phone asks them to unlock it for this
  ///
  /// In zh, this message translates to:
  /// **'把加密密钥交给新手机'**
  String get movingGive;

  /// Button: the user is logging in there
  ///
  /// In zh, this message translates to:
  /// **'是我，去核对图案'**
  String get movingMe;

  /// Button: they are not
  ///
  /// In zh, this message translates to:
  /// **'不是我'**
  String get movingNotMe;

  /// Title: the new phone does not ask any more
  ///
  /// In zh, this message translates to:
  /// **'那台手机不再等了'**
  String get movingAskedGone;

  /// Below movingAskedGone
  ///
  /// In zh, this message translates to:
  /// **'它取消了，或者等得太久。是你自己在登录的话，在那台手机上再来一次。'**
  String get movingAskedGoneText;

  /// Name of an emoji by its number in the Matrix specification ("SAS method: emoji"), below its picture. Two phones show seven of them, and the user compares: a name for each, all different.
  ///
  /// In zh, this message translates to:
  /// **'{number, select, 0{狗} 1{猫} 2{狮子} 3{马} 4{独角兽} 5{猪} 6{大象} 7{兔子} 8{熊猫} 9{公鸡} 10{企鹅} 11{乌龟} 12{鱼} 13{章鱼} 14{蝴蝶} 15{花} 16{树} 17{仙人掌} 18{蘑菇} 19{地球} 20{月亮} 21{云} 22{火} 23{香蕉} 24{苹果} 25{草莓} 26{玉米} 27{披萨} 28{蛋糕} 29{爱心} 30{笑脸} 31{机器人} 32{帽子} 33{眼镜} 34{扳手} 35{圣诞老人} 36{点赞} 37{雨伞} 38{沙漏} 39{闹钟} 40{礼物} 41{灯泡} 42{书} 43{铅笔} 44{回形针} 45{剪刀} 46{锁} 47{钥匙} 48{锤子} 49{电话} 50{旗子} 51{火车} 52{自行车} 53{飞机} 54{火箭} 55{奖杯} 56{足球} 57{吉他} 58{小号} 59{铃铛} 60{船锚} 61{耳机} 62{文件夹} 63{图钉} other{}}'**
  String movingEmoji(String number);

  /// Next to a progress bar on the old phone
  ///
  /// In zh, this message translates to:
  /// **'在等新手机'**
  String get movingWaitingNew;

  /// Title of the page where two phones show emoji to compare, while it starts
  ///
  /// In zh, this message translates to:
  /// **'核对图案'**
  String get movingVerify;
}

class _MovingLocalizationsDelegate
    extends LocalizationsDelegate<MovingLocalizations> {
  const _MovingLocalizationsDelegate();

  @override
  Future<MovingLocalizations> load(Locale locale) {
    return SynchronousFuture<MovingLocalizations>(
      lookupMovingLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_MovingLocalizationsDelegate old) => false;
}

MovingLocalizations lookupMovingLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return MovingLocalizationsEn();
    case 'zh':
      return MovingLocalizationsZh();
  }

  throw FlutterError(
    'MovingLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
