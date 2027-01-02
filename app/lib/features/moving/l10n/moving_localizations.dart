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
  /// **'重新设置加密，从现在开始用。'**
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

  /// In that list: proof of who wrote a message
  ///
  /// In zh, this message translates to:
  /// **'每条消息是谁写的'**
  String get movingRestoreWho;

  /// Below movingRestoreWho. The chats say so with conversationHandedOver
  ///
  /// In zh, this message translates to:
  /// **'服务器给回来的消息，App 核实不了是谁写的，会话里会写明。旧手机直接传的和备份文件里的，才核实得了。'**
  String get movingRestoreWhoText;

  /// In that list: which contacts the user has checked in person
  ///
  /// In zh, this message translates to:
  /// **'当面核对过谁'**
  String get movingRestoreContacts;

  /// Below movingRestoreContacts
  ///
  /// In zh, this message translates to:
  /// **'这台手机不知道，要再见面核对一次。以前的私聊里，也可能有几段先请你确认对方是谁。'**
  String get movingRestoreContactsText;

  /// In that list: the settings on the page called mePrivacy. Whom the user has blocked is on the server
  ///
  /// In zh, this message translates to:
  /// **'隐私设置'**
  String get movingRestoreSettings;

  /// Below movingRestoreSettings
  ///
  /// In zh, this message translates to:
  /// **'它们只存在手机里，恢复以后要重新设一次。'**
  String get movingRestoreSettingsText;

  /// Below movingServer instead of movingRestoreIntro, when the user has a choice of what opens the messages: their old phone, or the recovery key or password
  ///
  /// In zh, this message translates to:
  /// **'把服务器还留着的消息取回来：社群里的，和经过服务器的私聊。它们是加密的，选一种办法打开。'**
  String get movingRestoreLocked;

  /// Notice: no recovery key or password brings the keys of the account back. None was ever set up, or the last one was set up on a phone that did not finish it
  ///
  /// In zh, this message translates to:
  /// **'这个账号没有能用的恢复密钥'**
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

  /// Title of a notice once it is done
  ///
  /// In zh, this message translates to:
  /// **'隐私设置没有跟过来'**
  String get movingRestoredSettings;

  /// Below movingRestoredSettings. The words in quotation marks are the names of two switches, the title of the page where they are, and the title of another page that opens from there. The operator of the server can leave somebody out of that list, or put somebody in
  ///
  /// In zh, this message translates to:
  /// **'以前开过“隐藏 IP”或者“绝不使用服务器”的，到“私聊和隐私”里重新设一次。拉黑了谁，是照服务器上的名单来的，也在那里看一眼“拉黑名单”，少了谁、多了谁都改过来。'**
  String get movingRestoredSettingsText;

  /// Button below that: opens the page
  ///
  /// In zh, this message translates to:
  /// **'去设置'**
  String get movingRestoredSettingsGo;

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

  /// Below movingCompare. A phone gives up when the other one has not answered for a minute.
  ///
  /// In zh, this message translates to:
  /// **'把两台手机放在一起看，应该是同样的七个图案。画法可能不同，看下面的名字。两台手机都要在一分钟以内点好。'**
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

  /// Below movingOther. button is movingSame. Once the user has answered on both phones, the encryption keys are on their way for a moment.
  ///
  /// In zh, this message translates to:
  /// **'在那台手机上也点“{button}”。两台都点过了就等一会儿，先别离开这一页。'**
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

  /// Way: the old phone sends everything straight to this one
  ///
  /// In zh, this message translates to:
  /// **'从旧手机直接传'**
  String get movingPhone;

  /// What movingPhone brings, and what it needs
  ///
  /// In zh, this message translates to:
  /// **'两台手机放在一起，聊天记录和密钥全都过来。'**
  String get movingPhoneText;

  /// On the old phone: button and title of the page that scans the QR code of the new phone and sends everything to it
  ///
  /// In zh, this message translates to:
  /// **'传到新手机'**
  String get movingSend;

  /// Below movingSend, in a list
  ///
  /// In zh, this message translates to:
  /// **'两台手机放在一起，把聊天记录和密钥全都传过去'**
  String get movingSendText;

  /// Heading of the page on the new phone that shows a QR code
  ///
  /// In zh, this message translates to:
  /// **'用旧手机扫这个码'**
  String get movingShow;

  /// Below movingShow. strip is securityNewPhoneStrip and button is movingSend, as they stand on the old phone
  ///
  /// In zh, this message translates to:
  /// **'两台手机连同一个 Wi-Fi。在旧手机上打开 U社，点最上面的“{strip}”，再点“{button}”。'**
  String movingShowText(String strip, String button);

  /// For screen readers: the QR code on the new phone
  ///
  /// In zh, this message translates to:
  /// **'给旧手机扫的二维码'**
  String get movingShowCode;

  /// Notice on the page with the QR code, after an attempt that failed
  ///
  /// In zh, this message translates to:
  /// **'刚才没有连上。这是新的码，再扫一次。'**
  String get movingShowAgain;

  /// On the new phone: the identifier of the device
  ///
  /// In zh, this message translates to:
  /// **'这台手机的编号'**
  String get movingThisPhone;

  /// Below movingThisPhone
  ///
  /// In zh, this message translates to:
  /// **'旧手机扫完会显示同样的编号。这个码只给自己的旧手机扫。'**
  String get movingThisPhoneText;

  /// Heading while the two phones connect
  ///
  /// In zh, this message translates to:
  /// **'正在连接'**
  String get movingConnecting;

  /// On the new phone, below movingConnecting
  ///
  /// In zh, this message translates to:
  /// **'正在连接旧手机'**
  String get movingConnectingOld;

  /// On the old phone, below movingConnecting
  ///
  /// In zh, this message translates to:
  /// **'正在连接新手机'**
  String get movingConnectingNew;

  /// Heading on the old phone, above six digits
  ///
  /// In zh, this message translates to:
  /// **'在新手机上输入这六位数字'**
  String get movingDigits;

  /// Below movingDigits
  ///
  /// In zh, this message translates to:
  /// **'新手机靠它认出这台手机。只输到你手里的那一台上，不要告诉别人。'**
  String get movingDigitsText;

  /// Heading on the new phone, above a field for six digits
  ///
  /// In zh, this message translates to:
  /// **'输入旧手机上的六位数字'**
  String get movingEnter;

  /// Below movingEnter
  ///
  /// In zh, this message translates to:
  /// **'它们现在就在旧手机的屏幕上。'**
  String get movingEnterText;

  /// Label of the field for the six digits
  ///
  /// In zh, this message translates to:
  /// **'六位数字'**
  String get movingEnterField;

  /// Error below the field: these are not the digits
  ///
  /// In zh, this message translates to:
  /// **'不对。再看一眼旧手机的屏幕。'**
  String get movingEnterWrong;

  /// Title of a warning on the new phone, below the field for the digits
  ///
  /// In zh, this message translates to:
  /// **'旧手机上没有数字？'**
  String get movingNoDigits;

  /// Below movingNoDigits: somebody else has connected in place of the old phone
  ///
  /// In zh, this message translates to:
  /// **'那连上来的就不是它，可能有人在冒充。马上停下。'**
  String get movingNoDigitsText;

  /// Button below movingNoDigitsText
  ///
  /// In zh, this message translates to:
  /// **'没有数字，停下'**
  String get movingNoDigitsGo;

  /// Heading on the new phone while everything comes over
  ///
  /// In zh, this message translates to:
  /// **'正在传过来'**
  String get movingComing;

  /// Heading on the old phone while everything goes to the new one
  ///
  /// In zh, this message translates to:
  /// **'正在传过去'**
  String get movingGoing;

  /// Below movingComing and movingGoing
  ///
  /// In zh, this message translates to:
  /// **'传完以前，两台手机都停在这一页，不要锁屏，也不要分开太远。'**
  String get movingStayBoth;

  /// Heading on the new phone when it is done
  ///
  /// In zh, this message translates to:
  /// **'都过来了'**
  String get movingAllHere;

  /// Below movingAllHere
  ///
  /// In zh, this message translates to:
  /// **'{messages} 条消息，来自 {conversations} 个聊天和频道{files, plural, =0{} other{，还有 {files} 个图片、语音和文件}}。'**
  String movingAllHereText(int messages, int conversations, int files);

  /// Heading on the old phone when it is done
  ///
  /// In zh, this message translates to:
  /// **'都传过去了'**
  String get movingAllSent;

  /// Below movingAllSent. button is movingStart, as it stands on the new phone
  ///
  /// In zh, this message translates to:
  /// **'接着在新手机上点“{button}”，这台手机就会退出登录。这里的聊天记录还留着，只能看。'**
  String movingAllSentText(String button);

  /// Line at the top of every page of the old phone from then on, until the new one has the account; a tap opens more about it. button is movingStart, as it stands on the new phone
  ///
  /// In zh, this message translates to:
  /// **'都传过去了，去新手机上点“{button}”'**
  String movingAllSentStrip(String button);

  /// Notice when it is done: this many entries could not be read
  ///
  /// In zh, this message translates to:
  /// **'有 {count} 处读不出来，没有传。别的都在。'**
  String movingLeftOut(int count);

  /// Title of a notice on the new phone when it is done
  ///
  /// In zh, this message translates to:
  /// **'还有这一版 App 读不了的内容'**
  String get movingUpdate;

  /// Below movingUpdate
  ///
  /// In zh, this message translates to:
  /// **'先不要开始使用：更新这台手机上的 App，再从旧手机传一次。'**
  String get movingUpdateText;

  /// Heading: the user stopped it on one of the phones
  ///
  /// In zh, this message translates to:
  /// **'已经停下'**
  String get movingStopped;

  /// Below movingStopped, when nothing had come over yet
  ///
  /// In zh, this message translates to:
  /// **'什么都没有传。'**
  String get movingStoppedText;

  /// Below movingStopped, when a part had come over
  ///
  /// In zh, this message translates to:
  /// **'已经到新手机上的会留着，再来一次只传还缺的。'**
  String get movingStoppedPart;

  /// Heading: the connection broke while everything was on its way
  ///
  /// In zh, this message translates to:
  /// **'传到一半断了'**
  String get movingBroken;

  /// Below movingBroken
  ///
  /// In zh, this message translates to:
  /// **'两台手机上什么都没有丢。再来一次，只传还缺的。'**
  String get movingBrokenText;

  /// Heading on the new phone: it ran out of storage while everything was coming over
  ///
  /// In zh, this message translates to:
  /// **'这台手机放不下了'**
  String get movingFull;

  /// Below movingFull
  ///
  /// In zh, this message translates to:
  /// **'已经过来的会留着。腾出一些地方再来一次，只传还缺的。'**
  String get movingFullText;

  /// Heading: the two phones do not reach each other
  ///
  /// In zh, this message translates to:
  /// **'两台手机连不上'**
  String get movingFar;

  /// Below movingFar
  ///
  /// In zh, this message translates to:
  /// **'把它们连到同一个 Wi-Fi，再扫一次。有的 Wi-Fi 不让手机互相连接，比如酒店里的：换一个网络，或者改用备份文件。'**
  String get movingFarText;

  /// Heading on the new phone: whatever has connected is not the old phone, or the digits were wrong three times
  ///
  /// In zh, this message translates to:
  /// **'没有连上旧手机'**
  String get movingRefusedNew;

  /// Warning below movingRefusedNew
  ///
  /// In zh, this message translates to:
  /// **'连上来的不是它，或者六位数字输错了三次。可能有人在冒充它。什么都没有带过来。'**
  String get movingRefusedNewText;

  /// Heading on the old phone: the new one has turned it away
  ///
  /// In zh, this message translates to:
  /// **'新手机没有接受'**
  String get movingRefusedOld;

  /// Warning below movingRefusedOld
  ///
  /// In zh, this message translates to:
  /// **'六位数字输错了三次，或者连上的不是正在登录的那台手机。什么都没有传过去。'**
  String get movingRefusedOldText;

  /// What to do after movingRefusedNewText and movingRefusedOldText
  ///
  /// In zh, this message translates to:
  /// **'换一个网络再来，或者改用备份文件。'**
  String get movingRefusedGo;

  /// Heading: it did not work for another reason, which stands below
  ///
  /// In zh, this message translates to:
  /// **'没有传成'**
  String get movingFailed;

  /// Below the picture of the camera on the old phone. way is movingPhone, as it stands on the new phone
  ///
  /// In zh, this message translates to:
  /// **'在新手机上登录这个账号，选“{way}”，再扫它屏幕上的码。两台手机连同一个 Wi-Fi。'**
  String movingScanText(String way);

  /// Instead of the picture on a phone without a camera
  ///
  /// In zh, this message translates to:
  /// **'换手机可以改用备份文件。'**
  String get movingScanMissing;

  /// Button on the old phone: back to the camera
  ///
  /// In zh, this message translates to:
  /// **'再扫一次'**
  String get movingScanAgain;

  /// Title: the QR code is not of the phone that is logging in to the account
  ///
  /// In zh, this message translates to:
  /// **'这不是正在登录的那台手机'**
  String get movingOtherPhone;

  /// Below movingOtherPhone
  ///
  /// In zh, this message translates to:
  /// **'先在新手机上登录这个账号，再扫它屏幕上的码。什么都没有传出去。'**
  String get movingOtherPhoneText;

  /// Title: the two phones cannot understand each other
  ///
  /// In zh, this message translates to:
  /// **'两台手机上的 App 版本不一样'**
  String get movingVersions;

  /// Below movingVersions
  ///
  /// In zh, this message translates to:
  /// **'把两台都更新到最新版，再扫一次。'**
  String get movingVersionsText;

  /// Title: the user has scanned some other QR code on the old phone
  ///
  /// In zh, this message translates to:
  /// **'这不是新手机上的码'**
  String get movingNotCode;

  /// Below movingNotCode
  ///
  /// In zh, this message translates to:
  /// **'这里只扫自己的新手机屏幕上的那一个。'**
  String get movingNotCodeText;

  /// Heading on the old phone after scanning
  ///
  /// In zh, this message translates to:
  /// **'全都传给这台手机？'**
  String get movingSendAsk;

  /// Below movingSendAsk: what goes there, and what that means. The kind is key for a key identity, whose own key goes as well.
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{全部聊天记录、加密密钥和账号的密钥都会传过去。哪台手机拿到它们，就能看你的全部消息，也能登录你的账号。} other{全部聊天记录和加密密钥都会传过去。哪台手机拿到它们，就能看你的全部消息，也能冒充你发消息。}}'**
  String movingSendAskText(String kind);

  /// On the old phone: the identifier of the new one
  ///
  /// In zh, this message translates to:
  /// **'新手机的编号'**
  String get movingNewPhone;

  /// Below movingNewPhone
  ///
  /// In zh, this message translates to:
  /// **'和新手机屏幕上的编号一样，才是那一台。'**
  String get movingNewPhoneText;

  /// Title of a warning on the old phone after scanning
  ///
  /// In zh, this message translates to:
  /// **'有人叫你来扫码？'**
  String get movingSendCalled;

  /// Below movingSendCalled
  ///
  /// In zh, this message translates to:
  /// **'没有人有理由让你在这里扫码，说是为了“取消登录”也一样：让你扫的人想拿走你的全部聊天记录。新手机必须在你自己手里。'**
  String get movingSendCalledText;

  /// Button on the old phone: the user has compared the identifier and has the new phone in their hands
  ///
  /// In zh, this message translates to:
  /// **'它在我手里，开始传'**
  String get movingSendGo;

  /// In the dialog of the system that asks for the screen lock
  ///
  /// In zh, this message translates to:
  /// **'把聊天记录和密钥传到新手机'**
  String get movingSendReason;

  /// Below movingFarText, on an iPhone: title of a notice about the permission with this name in the settings of iOS
  ///
  /// In zh, this message translates to:
  /// **'“本地网络”打开了吗？'**
  String get movingLocalNetwork;

  /// Below movingLocalNetwork, above a button that opens the settings
  ///
  /// In zh, this message translates to:
  /// **'没有这个权限，iPhone 连不到旁边的手机。在手机的设置里打开。'**
  String get movingLocalNetworkText;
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
