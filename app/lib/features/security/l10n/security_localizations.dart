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
  /// **'用这部手机的指纹、面容或者锁屏密码打开。'**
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
  /// **'这部手机没有设锁屏密码，App 锁现在不起作用。'**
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
  /// **'App 锁用的就是手机自己的锁屏密码、指纹或者面容，这部手机还没有设。请在手机的设置里设好，再来打开 App 锁。'**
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
  /// **'这部手机要是丢了，聊天记录就找不回来了，谁也没有办法替你恢复。'**
  String get securityRecoveryMissingText;

  /// Button below securityRecoveryMissingText.
  ///
  /// In zh, this message translates to:
  /// **'去设置'**
  String get securityRecoverySetUp;

  /// Why the recovery key cannot be changed on this phone.
  ///
  /// In zh, this message translates to:
  /// **'这部手机上还没有这个账号的加密密钥。用旧手机、备份文件或者恢复密钥把它带过来以后，才能在这里换恢复密钥。'**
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
