// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'security_localizations_en.dart';
import 'security_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of SecurityLocalizations
/// returned by `SecurityLocalizations.of(context)`.
///
/// Applications need to include `SecurityLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/security_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: SecurityLocalizations.localizationsDelegates,
///   supportedLocales: SecurityLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the SecurityLocalizations.supportedLocales
/// property.
abstract class SecurityLocalizations {
  SecurityLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static SecurityLocalizations of(BuildContext context) {
    return Localizations.of<SecurityLocalizations>(
      context,
      SecurityLocalizations,
    )!;
  }

  static const LocalizationsDelegate<SecurityLocalizations> delegate =
      _SecurityLocalizationsDelegate();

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

  /// What the app shows in place of everything else while it is locked.
  ///
  /// In zh, this message translates to:
  /// **'U社 已锁定'**
  String get securityLockedTitle;

  /// Below securityLockedTitle: how the user gets in.
  ///
  /// In zh, this message translates to:
  /// **'用这台手机的指纹、面容或者锁屏密码打开。'**
  String get securityLockedText;

  /// Button that opens the dialog of the system for unlocking.
  ///
  /// In zh, this message translates to:
  /// **'解锁'**
  String get securityUnlock;

  /// What the dialog of the system says, when the user unlocks the app.
  ///
  /// In zh, this message translates to:
  /// **'解锁 U社'**
  String get securityUnlockReason;

  /// Shown for a moment when the app lock is on and the phone has no screen lock any more.
  ///
  /// In zh, this message translates to:
  /// **'这台手机没有设锁屏密码，App 锁现在不起作用。'**
  String get securityLockUseless;

  /// Switch in the settings: the app asks for what unlocks the phone.
  ///
  /// In zh, this message translates to:
  /// **'App 锁'**
  String get securityAppLock;

  /// Below securityAppLock: what it does.
  ///
  /// In zh, this message translates to:
  /// **'每次打开 App，先用指纹、面容或者锁屏密码解锁。'**
  String get securityAppLockText;

  /// What the dialog of the system says, when the user turns the app lock on.
  ///
  /// In zh, this message translates to:
  /// **'打开 App 锁'**
  String get securityAppLockOn;

  /// What the dialog of the system says, when the user turns the app lock off.
  ///
  /// In zh, this message translates to:
  /// **'关掉 App 锁'**
  String get securityAppLockOff;

  /// Title of the dialog when the user turns the app lock on and the phone has no screen lock.
  ///
  /// In zh, this message translates to:
  /// **'先给手机设一个锁屏密码'**
  String get securityNoScreenLockTitle;

  /// Below securityNoScreenLockTitle.
  ///
  /// In zh, this message translates to:
  /// **'App 锁用的就是手机自己的锁屏密码、指纹或者面容，这台手机还没有设。请在手机的设置里设好，再来打开 App 锁。'**
  String get securityNoScreenLockText;

  /// Title of the page about how the account logs in and what brings it back, and of the row on the Me tab that opens it. accountGuardForgotText names it.
  ///
  /// In zh, this message translates to:
  /// **'账号与备份'**
  String get securityAccount;

  /// Title of a section: how the account logs in.
  ///
  /// In zh, this message translates to:
  /// **'登录'**
  String get securityLogin;

  /// Below the words "Key identity": how it logs in.
  ///
  /// In zh, this message translates to:
  /// **'用 12 个词或者密钥文件登录'**
  String get securityLoginKey;

  /// The value of a passphrase or a recovery key: the account has one.
  ///
  /// In zh, this message translates to:
  /// **'已设'**
  String get securityIsSet;

  /// The value of a passphrase or a recovery key: the account has none.
  ///
  /// In zh, this message translates to:
  /// **'没有设'**
  String get securityNotSet;

  /// The login passphrase, which a login on a new phone needs besides the code.
  ///
  /// In zh, this message translates to:
  /// **'登录保护口令'**
  String get securityGuard;

  /// What the login passphrase is for.
  ///
  /// In zh, this message translates to:
  /// **'手机号可能被收回给别人，邮箱也可能被盗。设了口令，在新手机上登录除了验证码还要输入它，拿到号码或者邮箱的人就进不来。'**
  String get securityGuardIntro;

  /// When the login passphrase was set or changed; the time follows.
  ///
  /// In zh, this message translates to:
  /// **'上次设置'**
  String get securityGuardSetAt;

  /// Below the login passphrase: what to do after forgetting it.
  ///
  /// In zh, this message translates to:
  /// **'忘了口令，也在这里更改或者关掉：收一次验证码就行，不用输入原来的。'**
  String get securityGuardForgotten;

  /// Button: sets a login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'设一个口令'**
  String get securityGuardSet;

  /// Button: changes the login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'更改口令'**
  String get securityGuardChange;

  /// Button: takes the login passphrase away.
  ///
  /// In zh, this message translates to:
  /// **'关掉口令'**
  String get securityGuardRemove;

  /// Warning: somebody typed a wrong login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'有人输错过登录保护口令'**
  String get securityGuardWrongTitle;

  /// Below securityGuardWrongTitle. The method is email or phone.
  ///
  /// In zh, this message translates to:
  /// **'一共 {count} 次，最近一次在 {time}。先输对验证码才会问口令。不是你自己输错的话，就是有人看得到发给你的验证码，{method, select, email{请马上换掉邮箱的密码} other{请马上问运营商，号码有没有被补卡或者转走}}。'**
  String securityGuardWrong(int count, String time, String method);

  /// Asks for a new login passphrase. The dialog of the system says it, too.
  ///
  /// In zh, this message translates to:
  /// **'设一个登录保护口令'**
  String get securityGuardNewHeading;

  /// Asks for another login passphrase. The dialog of the system says it, too.
  ///
  /// In zh, this message translates to:
  /// **'更改登录保护口令'**
  String get securityGuardChangeHeading;

  /// Asks for the code before the login passphrase is taken away. The dialog of the system says it, too.
  ///
  /// In zh, this message translates to:
  /// **'关掉登录保护口令'**
  String get securityGuardRemoveHeading;

  /// What a login passphrase must be like.
  ///
  /// In zh, this message translates to:
  /// **'至少 8 个字符，几个不相干的词连起来就很好。不要用邮箱的密码、你的号码或者生日。请记牢它：手机丢了，又忘了口令，就只能找服务器的运营者帮忙。'**
  String get securityGuardNewIntro;

  /// Label of the field for a new login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'口令'**
  String get securityGuardNew;

  /// Below the field for a new login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'至少 8 个字符'**
  String get securityGuardNewHint;

  /// Below the field for a new login passphrase: the server found it too weak.
  ///
  /// In zh, this message translates to:
  /// **'太好猜了，请换一个。不要用常见的口令，也不要用你的邮箱或者号码。'**
  String get securityGuardWeak;

  /// What else happens when a login passphrase is set.
  ///
  /// In zh, this message translates to:
  /// **'设好以后，登录着这个账号的其他设备都会退出，正在登录的那台也一样。'**
  String get securityGuardOthers;

  /// Asks for the code before another login passphrase counts.
  ///
  /// In zh, this message translates to:
  /// **'确认以后，新的口令才算数，登录着这个账号的其他设备都会退出。'**
  String get securityGuardChangeText;

  /// Asks for the code before the login passphrase is taken away.
  ///
  /// In zh, this message translates to:
  /// **'关掉以后，在新手机上登录只要验证码。'**
  String get securityGuardRemoveText;

  /// Shown for a moment: the login passphrase is set.
  ///
  /// In zh, this message translates to:
  /// **'登录保护口令设好了'**
  String get securityGuardIsSet;

  /// Shown for a moment: the login passphrase was taken away.
  ///
  /// In zh, this message translates to:
  /// **'登录保护口令关掉了'**
  String get securityGuardIsOff;

  /// Notice while the core library makes the encryption keys of the account, or fetches them. It does so on its own.
  ///
  /// In zh, this message translates to:
  /// **'还在为这个账号准备加密'**
  String get securitySettingUp;

  /// Below securitySettingUp.
  ///
  /// In zh, this message translates to:
  /// **'连上服务器就会做完，不用你做什么。'**
  String get securitySettingUpText;

  /// Below securitySettingUp when the user has set up encryption anew and the connection broke, or the app was closed, before that was done.
  ///
  /// In zh, this message translates to:
  /// **'上次重新设置加密还没有做完，连上服务器就会接着做。做完以前，旧的恢复密钥和恢复密码可能还有用。'**
  String get securitySettingUpAgainText;

  /// Title of a section: what brings the account back without this phone.
  ///
  /// In zh, this message translates to:
  /// **'丢了手机怎么办'**
  String get securityLostPhone;

  /// Below securityLostPhone and the recovery key or password.
  ///
  /// In zh, this message translates to:
  /// **'在新手机上登录以后输入它，就能接着用这个账号，找回服务器上还留着的消息。'**
  String get securityLostPhoneText;

  /// The key that opens the account’s messages on a new phone.
  ///
  /// In zh, this message translates to:
  /// **'恢复密钥'**
  String get securityRecoveryKey;

  /// A password of the user’s own that does the same as a recovery key.
  ///
  /// In zh, this message translates to:
  /// **'恢复密码'**
  String get securityRecoveryPassword;

  /// Warning, and on the Me tab: the account has neither a recovery key nor a recovery password.
  ///
  /// In zh, this message translates to:
  /// **'没有恢复密钥'**
  String get securityRecoveryMissing;

  /// Below securityRecoveryMissing.
  ///
  /// In zh, this message translates to:
  /// **'这台手机要是丢了，聊天记录就找不回来了，谁也没有办法替你恢复。'**
  String get securityRecoveryMissingText;

  /// Button below securityRecoveryMissingText.
  ///
  /// In zh, this message translates to:
  /// **'去设置'**
  String get securityRecoverySetUp;

  /// Why the recovery key cannot be changed on this phone.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上还没有这个账号的加密密钥。先用旧手机、备份文件、恢复密钥或者恢复密码把它带过来，才能在这里换新的。'**
  String get securityRecoveryNotHeld;

  /// Title of a section: the 12 words and the key file of a key identity.
  ///
  /// In zh, this message translates to:
  /// **'身份备份'**
  String get securityIdentityBackup;

  /// Below securityIdentityBackup.
  ///
  /// In zh, this message translates to:
  /// **'手机丢了，就靠它登录，找回服务器上还留着的消息。隔一段时间核对一次，看看备份还在不在、对不对。'**
  String get securityIdentityBackupText;

  /// Page with the phones that are logged in to the account, and the row that opens it
  ///
  /// In zh, this message translates to:
  /// **'登录设备'**
  String get securityDevices;

  /// Heading above the phone that the app runs on, in the list of devices
  ///
  /// In zh, this message translates to:
  /// **'这台手机'**
  String get securityThisPhone;

  /// Heading above the other phones that are logged in to the account
  ///
  /// In zh, this message translates to:
  /// **'其他设备'**
  String get securityOtherDevices;

  /// Below this phone, when no other one is logged in to the account
  ///
  /// In zh, this message translates to:
  /// **'没有别的设备登录着这个账号。'**
  String get securityDevicesNone;

  /// Below the other phones that are logged in to the account
  ///
  /// In zh, this message translates to:
  /// **'名字是那台设备登录的时候自己报的，不一定是真的。点一台设备，可以移除它。'**
  String get securityDevicesNote;

  /// In place of the name of a device that has none
  ///
  /// In zh, this message translates to:
  /// **'没有名字的设备'**
  String get securityDeviceNoName;

  /// Below the name of a new phone that is logging in to the account right now
  ///
  /// In zh, this message translates to:
  /// **'正在登录这个账号'**
  String get securityDeviceTakingOver;

  /// Below the name of a device: when the server last heard from it
  ///
  /// In zh, this message translates to:
  /// **'最近在线：{time}'**
  String securityDeviceSeen(String time);

  /// In place of securityDeviceSeen, when the server does not know when the device was online
  ///
  /// In zh, this message translates to:
  /// **'最近在线：没有记录'**
  String get securityDeviceNotSeen;

  /// Label of the time when the server last heard from a device
  ///
  /// In zh, this message translates to:
  /// **'最近在线'**
  String get securityDeviceSeenTitle;

  /// In place of the time, when the server does not know when a device was online
  ///
  /// In zh, this message translates to:
  /// **'没有记录'**
  String get securityDeviceNeverSeen;

  /// Label of whether the account has verified a device
  ///
  /// In zh, this message translates to:
  /// **'验证'**
  String get securityDeviceVerification;

  /// The account has verified this device: it can read encrypted messages
  ///
  /// In zh, this message translates to:
  /// **'验证过'**
  String get securityDeviceVerified;

  /// The account has not verified this device: a new phone, or that of somebody else
  ///
  /// In zh, this message translates to:
  /// **'没有验证过'**
  String get securityDeviceUnverified;

  /// About a device that the account has not verified: a new phone of the user, or that of somebody who got into the account. For a key identity (kind is key) that somebody has the key
  ///
  /// In zh, this message translates to:
  /// **'它读不了加密的消息。是你自己正在登录的新手机，就去那台手机上继续。{kind, select, key{不是的话，有人拿到了你的 12 个词或者密钥文件：先移除它，再更换密钥。} other{不是的话，有人登进了你的账号：先移除它，再换掉邮箱、Google 或者 Apple 账号的密码。用验证码登录的，还要设一个登录保护口令。}}'**
  String securityDeviceWarning(String kind);

  /// Heading and button: log another device out of the account
  ///
  /// In zh, this message translates to:
  /// **'移除这台设备'**
  String get securityDeviceRemove;

  /// What removing a device does, and what it does not. On the phone of a key identity (kind is key) the key stays, too
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{它会马上退出这个账号。它上面的聊天记录和密钥还留在它那里：拿着它的人看得到记录，也能用密钥再登录。手机丢了或者被人拿走了，移除之后还要更换密钥。} other{它会马上退出这个账号。它上面已经有的聊天记录还留在它那里，拿着它的人照样看得到。}}'**
  String securityDeviceRemoveText(String kind);

  /// Button: remove the device now
  ///
  /// In zh, this message translates to:
  /// **'移除'**
  String get securityDeviceRemoveGo;

  /// Shown for a moment after a device was removed
  ///
  /// In zh, this message translates to:
  /// **'设备已经移除'**
  String get securityDeviceRemoved;

  /// The device that the user wants to remove is not logged in any more
  ///
  /// In zh, this message translates to:
  /// **'这台设备已经不在这个账号里了。'**
  String get securityDeviceGone;

  /// Page and button: log this phone out of the account
  ///
  /// In zh, this message translates to:
  /// **'退出登录'**
  String get securityLogOut;

  /// What logging out does
  ///
  /// In zh, this message translates to:
  /// **'退出以后，这台手机收不到新消息，也发不了消息。账号还在，可以重新登录。'**
  String get securityLogOutText;

  /// Heading above the choice what happens to the messages on this phone when the user logs out or deletes the account
  ///
  /// In zh, this message translates to:
  /// **'这台手机上的聊天记录'**
  String get securityMessagesHere;

  /// Choice: the messages stay on this phone
  ///
  /// In zh, this message translates to:
  /// **'留着'**
  String get securityMessagesKeep;

  /// What keeping the messages means after logging out
  ///
  /// In zh, this message translates to:
  /// **'退出以后只能看，重新登录了接着用。'**
  String get securityMessagesKeepLogOut;

  /// What keeping the messages means after the account was deleted
  ///
  /// In zh, this message translates to:
  /// **'注销以后只能看。'**
  String get securityMessagesKeepDelete;

  /// Choice: the messages are deleted from this phone
  ///
  /// In zh, this message translates to:
  /// **'全部删掉'**
  String get securityMessagesDelete;

  /// What deleting the messages means
  ///
  /// In zh, this message translates to:
  /// **'聊天记录、密钥和设置都从这台手机上删掉。两台手机直接传的私聊别处没有，删掉就找不回来了。'**
  String get securityMessagesDeleteText;

  /// Title of the warning for a key identity that logs out
  ///
  /// In zh, this message translates to:
  /// **'退出以后，密钥不留在这台手机上'**
  String get securityLogOutKeyLeaves;

  /// The warning for a key identity that logs out
  ///
  /// In zh, this message translates to:
  /// **'再登录要用 12 个词或者密钥文件。两样都没有，这个账号就永远找不回来了。先核对一遍你手里的备份。'**
  String get securityLogOutKeyLeavesText;

  /// Button in that warning: opens the page where the user checks the backup
  ///
  /// In zh, this message translates to:
  /// **'去核对'**
  String get securityLogOutCheck;

  /// The warning for an account without a recovery key that logs out
  ///
  /// In zh, this message translates to:
  /// **'重新登录以后，服务器上加密的聊天记录谁也读不了，包括你自己。先设一个恢复密钥，再退出。'**
  String get securityLogOutNoRecovery;

  /// Question before a key identity logs out
  ///
  /// In zh, this message translates to:
  /// **'手里有备份吗？'**
  String get securityLogOutSure;

  /// The same question in full
  ///
  /// In zh, this message translates to:
  /// **'没有 12 个词，也没有密钥文件的话，退出以后这个账号就找不回来了。'**
  String get securityLogOutSureText;

  /// Button: the user has a backup and logs out
  ///
  /// In zh, this message translates to:
  /// **'有，退出登录'**
  String get securityLogOutSureGo;

  /// Question before the user logs out and deletes the messages
  ///
  /// In zh, this message translates to:
  /// **'退出，并删掉聊天记录？'**
  String get securityLogOutDelete;

  /// The same question in full
  ///
  /// In zh, this message translates to:
  /// **'这个账号的聊天记录、密钥和设置都会从这台手机上删掉，找不回来。'**
  String get securityLogOutDeleteText;

  /// Button: log out and delete the messages
  ///
  /// In zh, this message translates to:
  /// **'退出并删掉'**
  String get securityLogOutDeleteGo;

  /// Shown for a moment after the user has logged out
  ///
  /// In zh, this message translates to:
  /// **'已经退出登录'**
  String get securityLoggedOut;

  /// Page and button: delete what is left on this phone of an account that is not logged in any more
  ///
  /// In zh, this message translates to:
  /// **'删掉这台手机上的账号'**
  String get securityRemoveAccount;

  /// What that does
  ///
  /// In zh, this message translates to:
  /// **'这个账号的聊天记录和设置都会从这台手机上删掉，找不回来。之后可以登录别的账号。'**
  String get securityRemoveAccountText;

  /// Page and button: delete the account for good; the website calls it the same
  ///
  /// In zh, this message translates to:
  /// **'注销账号'**
  String get securityDelete;

  /// What deleting the account means, first of all
  ///
  /// In zh, this message translates to:
  /// **'注销以后，这个账号永远恢复不了。'**
  String get securityDeleteText;

  /// Title of the notice that the account owns communities, which it cannot when it is deleted
  ///
  /// In zh, this message translates to:
  /// **'名下还有 {count} 个社群'**
  String securityDeleteOwns(int count);

  /// What to do about it; the communities follow
  ///
  /// In zh, this message translates to:
  /// **'先转让给别人，或者解散，才能注销。'**
  String get securityDeleteOwnsText;

  /// The same for an account that the operator of the server has suspended: the server refuses both. An operator can close a community
  ///
  /// In zh, this message translates to:
  /// **'先转让给别人，或者解散，才能注销。账号暂停的时候这两样都做不了：不想等暂停解除，就请服务器的运营者来关闭社群。'**
  String get securityDeleteOwnsSuspended;

  /// The server refused to delete an account that owns communities
  ///
  /// In zh, this message translates to:
  /// **'这个账号名下还有社群，先转让或者解散，才能注销。'**
  String get securityDeleteOwnsError;

  /// Heading above what happens when the account is deleted
  ///
  /// In zh, this message translates to:
  /// **'注销之后'**
  String get securityDeleteAfter;

  /// What happens when the account is deleted: in short
  ///
  /// In zh, this message translates to:
  /// **'退出所有的设备、聊天和社群'**
  String get securityDeleteLeaves;

  /// The same in full
  ///
  /// In zh, this message translates to:
  /// **'名字和头像也会清空。'**
  String get securityDeleteLeavesText;

  /// What deleting the account does not do: in short
  ///
  /// In zh, this message translates to:
  /// **'发过的消息还在'**
  String get securityDeleteStays;

  /// The same in full
  ///
  /// In zh, this message translates to:
  /// **'当时在聊天里的人仍然看得到，以后加入的人看不到。其他服务器上已有的副本删不掉。'**
  String get securityDeleteStaysText;

  /// What happens to the account ID: in short
  ///
  /// In zh, this message translates to:
  /// **'账号 ID 不能再用'**
  String get securityDeleteId;

  /// The same in full. A key identity (kind is key) registered no address
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{谁也不能再注册它，包括你自己：你的密钥在这台服务器上不能再注册账号。} other{谁也不能再注册它。注册时用的邮箱、手机号或者 Google、Apple 账号可以再注册，得到的是一个新账号。}}'**
  String securityDeleteIdText(String kind);

  /// Before the user shows that the account is theirs, after which it is deleted
  ///
  /// In zh, this message translates to:
  /// **'验证通过，账号就马上注销，没有办法恢复。'**
  String get securityDeleteVerify;

  /// The account has a login passphrase, which deleting it needs, too
  ///
  /// In zh, this message translates to:
  /// **'验证码对了。这个账号设了登录保护口令，注销也要用它。'**
  String get securityDeleteGuard;

  /// What to do about a forgotten login passphrase on a phone that is logged in
  ///
  /// In zh, this message translates to:
  /// **'回到“我的”，打开“账号与备份”，收一次验证码就能更改或者关掉口令。然后再来注销。'**
  String get securityDeleteGuardForgot;

  /// Last question before a key identity is deleted
  ///
  /// In zh, this message translates to:
  /// **'真的要注销吗？'**
  String get securityDeleteSure;

  /// The same question in full
  ///
  /// In zh, this message translates to:
  /// **'点“注销账号”，账号就马上注销，没有办法恢复。'**
  String get securityDeleteSureText;

  /// The account was deleted
  ///
  /// In zh, this message translates to:
  /// **'账号已经注销'**
  String get securityDeleted;

  /// After deleting the account: the messages on this phone are still there
  ///
  /// In zh, this message translates to:
  /// **'这台手机上的聊天记录还在，只能看。不想留了，可以在“我的”里删掉。'**
  String get securityDeletedKept;

  /// After deleting the account: nothing is left on this phone
  ///
  /// In zh, this message translates to:
  /// **'这台手机上的聊天记录也删掉了。'**
  String get securityDeletedAll;

  /// Title of the note for somebody who logged in with Apple
  ///
  /// In zh, this message translates to:
  /// **'还有一步要你自己做'**
  String get securityDeletedApple;

  /// What somebody who logged in with Apple does themselves; the words of the settings are those of an iPhone. The website says the same
  ///
  /// In zh, this message translates to:
  /// **'Apple 那边仍然记着你在 U社 用过“通过 Apple 登录”，服务器去不掉。在 iPhone 上打开“设置”，点你的名字，点“通过 Apple 登录”，选 U社，再点“删除”。'**
  String get securityDeletedAppleText;

  /// Link to the page of Apple about it
  ///
  /// In zh, this message translates to:
  /// **'Apple 的说明'**
  String get securityDeletedAppleHelp;

  /// The address of that page of Apple in this language
  ///
  /// In zh, this message translates to:
  /// **'https://support.apple.com/zh-cn/102571'**
  String get securityDeletedAppleUrl;

  /// Button: closes a page that only tells something
  ///
  /// In zh, this message translates to:
  /// **'知道了'**
  String get securityDone;

  /// Line at the top of every page while another phone is logging in to the account; a tap opens more about it
  ///
  /// In zh, this message translates to:
  /// **'另一台手机正在登录你的账号'**
  String get securityNewPhoneStrip;

  /// Page about another phone that is logging in to the account right now
  ///
  /// In zh, this message translates to:
  /// **'另一台手机正在登录'**
  String get securityNewPhone;

  /// What that leads to
  ///
  /// In zh, this message translates to:
  /// **'登录做完以后，账号换到那台手机上用，这台手机会退出登录。'**
  String get securityNewPhoneText;

  /// Below its name
  ///
  /// In zh, this message translates to:
  /// **'名字是它自己报的，不能当真。'**
  String get securityNewPhoneNameNote;

  /// Title: what to do for a user who is logging in there themselves
  ///
  /// In zh, this message translates to:
  /// **'是你自己？'**
  String get securityNewPhoneYou;

  /// Below securityNewPhoneYou: the user goes on with the new phone
  ///
  /// In zh, this message translates to:
  /// **'去那台手机上接着做就行。要在这里做什么，它会告诉你。'**
  String get securityNewPhoneYouText;

  /// Title: what to do for a user who is not
  ///
  /// In zh, this message translates to:
  /// **'不是你？'**
  String get securityNewPhoneNotYou;

  /// What that means, and what to do, by how the account logs in; emailGuard and phoneGuard are for an account that has a login passphrase already
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, email{那就有人看得到你邮箱里的验证码。马上设一个登录保护口令：那台手机会退出，以后登录也要用它。然后换掉邮箱的密码。} emailGuard{那就有人看得到你邮箱里的验证码，还知道登录保护口令。马上换一个口令，那台手机就会退出。然后换掉邮箱的密码。} phone{那就有人收得到你的短信。马上设一个登录保护口令：那台手机会退出，以后登录也要用它。然后问问运营商，号码是不是被人补办了。} phoneGuard{那就有人收得到你的短信，还知道登录保护口令。马上换一个口令，那台手机就会退出。然后问问运营商，号码是不是被人补办了。} google{那就有人进了你的 Google 账号。马上移除那台手机，然后换掉 Google 账号的密码。} apple{那就有人进了你的 Apple 账号。马上移除那台手机，然后换掉 Apple 账号的密码。} key{那就有人拿到了你的 12 个词或者密钥文件。马上移除那台手机，然后更换密钥。} other{马上移除那台手机。}}'**
  String securityNewPhoneNotYouText(String kind);

  /// Button for a user who is not logging in anywhere: sets a login passphrase, which logs the other phone out
  ///
  /// In zh, this message translates to:
  /// **'不是我，设登录保护口令'**
  String get securityNewPhoneSetGuard;

  /// The same where the account has a login passphrase already
  ///
  /// In zh, this message translates to:
  /// **'不是我，换登录保护口令'**
  String get securityNewPhoneChangeGuard;

  /// Button for a user who is not logging in anywhere: logs the other phone out
  ///
  /// In zh, this message translates to:
  /// **'不是我，移除那台手机'**
  String get securityNewPhoneRemove;

  /// The same, beside the button that sets a login passphrase
  ///
  /// In zh, this message translates to:
  /// **'只移除那台手机'**
  String get securityNewPhoneOnlyRemove;

  /// The same page once the other phone is not logging in any more
  ///
  /// In zh, this message translates to:
  /// **'那台手机不再登录了'**
  String get securityNewPhoneOver;

  /// What that means
  ///
  /// In zh, this message translates to:
  /// **'账号还在这台手机上，和原来一样。'**
  String get securityNewPhoneOverText;

  /// Title: what is left to do for a user who was not logging in there
  ///
  /// In zh, this message translates to:
  /// **'刚才不是你的话'**
  String get securityNewPhoneAfter;

  /// What is left to do, by how the account logs in
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, email{还没有换邮箱密码的，现在就换：有人看得到里面的验证码。} phone{问问运营商，号码是不是被人补办了：有人收得到你的短信。} google{还没有换 Google 账号密码的，现在就换：有人进得去。} apple{还没有换 Apple 账号密码的，现在就换：有人进得去。} key{更换密钥：那个人手里有你的 12 个词或者密钥文件，随时能再登录。} other{看看“登录设备”里还有没有不认识的。}}'**
  String securityNewPhoneAfterText(String kind);

  /// Below securityDeviceRemoved, on the page that comes after a device was removed
  ///
  /// In zh, this message translates to:
  /// **'它上面的聊天记录和密钥还留在它那里。'**
  String get securityRemovedText;

  /// Above securityRemovedLostText
  ///
  /// In zh, this message translates to:
  /// **'它丢了，或者被人拿走了？'**
  String get securityRemovedLost;

  /// What to do after a phone that is lost or was taken away was removed from the account
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{拿着它的人能用里面的密钥再登录。更换密钥，他就登录不了了。} other{拿着它的人可能拿到了账号的加密密钥，用它冒充你，或者看以后的消息。重新设置加密，他手里的就没有用了。}}'**
  String securityRemovedLostText(String kind);

  /// Above securityRemovedStrangerText
  ///
  /// In zh, this message translates to:
  /// **'你不认识它？'**
  String get securityRemovedStranger;

  /// After a device that nobody has verified was removed from the account of a key identity
  ///
  /// In zh, this message translates to:
  /// **'那就有人拿到了你的 12 个词或者密钥文件，随时能再登录。更换密钥，他就登录不了了。'**
  String get securityRemovedStrangerText;

  /// Button: nothing more has to be done about the device that was removed
  ///
  /// In zh, this message translates to:
  /// **'不用，设备在我手里'**
  String get securityRemovedFine;

  /// Heading above the notices about the security of the account
  ///
  /// In zh, this message translates to:
  /// **'安全提醒'**
  String get securityAlerts;

  /// Notice: somebody else holds the key of the account and has replaced it
  ///
  /// In zh, this message translates to:
  /// **'有人换过这个账号的密钥'**
  String get securityAlertKeyLeaked;

  /// Below securityAlertKeyLeaked
  ///
  /// In zh, this message translates to:
  /// **'你的 12 个词或者密钥文件在别人手里了。现在就更换密钥：换好以后，他手里的那一份就登录不了。'**
  String get securityAlertKeyLeakedText;

  /// Above securityAlertKeyLeakedYouText
  ///
  /// In zh, this message translates to:
  /// **'是你自己在别的手机上换的？'**
  String get securityAlertKeyLeakedYou;

  /// Below securityAlertKeyLeakedYou
  ///
  /// In zh, this message translates to:
  /// **'那就在这台手机上退出登录，再用新的备份登录。'**
  String get securityAlertKeyLeakedYouText;

  /// Notice: the account has other encryption keys than this phone
  ///
  /// In zh, this message translates to:
  /// **'账号的加密在别处重新设置过'**
  String get securityAlertReplaced;

  /// Below securityAlertReplaced
  ///
  /// In zh, this message translates to:
  /// **'可能是你自己在别的手机上设置的，也可能是有人进了你的账号。弄清楚以前，不要用别的手机来验证这一台。'**
  String get securityAlertReplacedText;

  /// Button: it was somebody else
  ///
  /// In zh, this message translates to:
  /// **'不是我'**
  String get securityAlertReplacedNotMe;

  /// Button: the user did it
  ///
  /// In zh, this message translates to:
  /// **'是我自己设置的'**
  String get securityAlertReplacedMe;

  /// Notice: this phone has set up the encryption of the account anew on its own
  ///
  /// In zh, this message translates to:
  /// **'App 重新设置过加密'**
  String get securityAlertRebuilt;

  /// Below securityAlertRebuilt; the key of the account was replaced earlier, and the server did not give back what belongs to it
  ///
  /// In zh, this message translates to:
  /// **'这个账号换过密钥，服务器却没有交回新密钥的加密资料，App 就重新做了一份。联系人要重新确认是你，当面核对过的要再核对一次。只留在服务器上的旧消息，可能打不开了。'**
  String get securityAlertRebuiltText;

  /// Notice: somebody used a key that the user has replaced
  ///
  /// In zh, this message translates to:
  /// **'有人用了你换掉的旧密钥'**
  String get securityAlertOldKey;

  /// Below securityAlertOldKey
  ///
  /// In zh, this message translates to:
  /// **'他拿旧密钥冒充你，服务器还让别人看到了。看到的联系人会收到警告，要和你当面核对一次才会消失。App 已经改了回来，再换一次密钥也没有用。'**
  String get securityAlertOldKeyText;

  /// Notice: a new phone cannot get some earlier messages from the server
  ///
  /// In zh, this message translates to:
  /// **'有些以前的消息，新手机上找不回来'**
  String get securityAlertMessagesLost;

  /// Below securityAlertMessagesLost
  ///
  /// In zh, this message translates to:
  /// **'更换密钥的时候，服务器没有把它们的密钥全部交回来。这台手机上的照常能看。换新手机时，要从这台手机上传过去，或者用备份文件。'**
  String get securityAlertMessagesLostText;

  /// Notice: this phone does not know how the key of the account was replaced earlier
  ///
  /// In zh, this message translates to:
  /// **'联系人核对不了你的身份'**
  String get securityAlertHistory;

  /// Below securityAlertHistory
  ///
  /// In zh, this message translates to:
  /// **'这个账号换过密钥，这台手机却查不到是怎样换的，拿不出证明。请导入最后一次换密钥以后存的密钥文件或者备份文件。'**
  String get securityAlertHistoryText;

  /// Notice: the key of the account cannot be read from the storage of this phone
  ///
  /// In zh, this message translates to:
  /// **'这台手机读不出账号的密钥'**
  String get securityAlertUnreadable;

  /// Below securityAlertUnreadable
  ///
  /// In zh, this message translates to:
  /// **'用备份重新登录一次就好。先核对手里的备份，确认它是对的，再退出登录。'**
  String get securityAlertUnreadableText;

  /// The backup turned out to be good
  ///
  /// In zh, this message translates to:
  /// **'备份是对的。现在退出登录，再用它登录。'**
  String get securityAlertUnreadableGood;

  /// Above securityAlertUnreadableNoneText
  ///
  /// In zh, this message translates to:
  /// **'没有备份，就不要退出登录'**
  String get securityAlertUnreadableNone;

  /// Below securityAlertUnreadableNone
  ///
  /// In zh, this message translates to:
  /// **'退出以后，谁也进不去这个账号，包括你自己。留着登录，还能看这台手机上的聊天记录。'**
  String get securityAlertUnreadableNoneText;

  /// Notice: a newer version of the app has written something that this one cannot read
  ///
  /// In zh, this message translates to:
  /// **'请更新 App'**
  String get securityAlertUpdate;

  /// Below securityAlertUpdate
  ///
  /// In zh, this message translates to:
  /// **'这个账号用过更新版本的 App，有些内容这个版本读不了。更新以后就好。'**
  String get securityAlertUpdateText;

  /// Heading of the page on what to do when somebody has got into the account
  ///
  /// In zh, this message translates to:
  /// **'有人进了你的账号'**
  String get securityIntruder;

  /// Below securityIntruder
  ///
  /// In zh, this message translates to:
  /// **'按顺序做完这几件事。别的手机请你验证的话，一律拒绝。'**
  String get securityIntruderText;

  /// First thing to do; opens the list of devices
  ///
  /// In zh, this message translates to:
  /// **'移除不认识的设备'**
  String get securityIntruderDevices;

  /// Below securityIntruderDevices
  ///
  /// In zh, this message translates to:
  /// **'看看“登录设备”里有没有。'**
  String get securityIntruderDevicesText;

  /// Second thing to do: keep them from logging in again. method is how the account logs in; guard says that it has a login passphrase
  ///
  /// In zh, this message translates to:
  /// **'{method, select, google{换掉 Google 账号的密码} apple{换掉 Apple 账号的密码} guard{换一个登录保护口令} other{设一个登录保护口令}}'**
  String securityIntruderLogin(String method);

  /// Below securityIntruderLogin
  ///
  /// In zh, this message translates to:
  /// **'{method, select, google{他能用你的 Google 账号登录进来。} apple{他能用你的 Apple 账号登录进来。} email{他看得到你邮箱里的验证码。邮箱的密码也要换。} phone{他收得到你的短信。再问问运营商，号码是不是被人补办了。} other{免得他再登录进来。}}'**
  String securityIntruderLoginText(String method);

  /// Below securityIntruderReset
  ///
  /// In zh, this message translates to:
  /// **'他换上去的加密密钥就作废了。'**
  String get securityIntruderResetText;

  /// Below securityIntruderKey
  ///
  /// In zh, this message translates to:
  /// **'他手里有你的 12 个词或者密钥文件，换了才挡得住他。'**
  String get securityIntruderKeyText;

  /// Line on the main pages some days after signing up without a recovery key or password; a tap leads to setting one up
  ///
  /// In zh, this message translates to:
  /// **'没有恢复密钥，手机丢了就找不回记录'**
  String get securityAlertRecovery;

  /// Below securityAppLock on Android: what it does. Before version 13 Android has one switch for screenshots and the list of recent apps.
  ///
  /// In zh, this message translates to:
  /// **'每次打开 App，先用指纹、面容或者锁屏密码解锁。安卓 12 和更早的手机，开了它就不能截屏。'**
  String get securityAppLockTextAndroid;
}

class _SecurityLocalizationsDelegate
    extends LocalizationsDelegate<SecurityLocalizations> {
  const _SecurityLocalizationsDelegate();

  @override
  Future<SecurityLocalizations> load(Locale locale) {
    return SynchronousFuture<SecurityLocalizations>(
      lookupSecurityLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_SecurityLocalizationsDelegate old) => false;
}

SecurityLocalizations lookupSecurityLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return SecurityLocalizationsEn();
    case 'zh':
      return SecurityLocalizationsZh();
  }

  throw FlutterError(
    'SecurityLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
