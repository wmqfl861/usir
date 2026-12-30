// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'recovery_localizations_en.dart';
import 'recovery_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of RecoveryLocalizations
/// returned by `RecoveryLocalizations.of(context)`.
///
/// Applications need to include `RecoveryLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/recovery_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: RecoveryLocalizations.localizationsDelegates,
///   supportedLocales: RecoveryLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the RecoveryLocalizations.supportedLocales
/// property.
abstract class RecoveryLocalizations {
  RecoveryLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static RecoveryLocalizations of(BuildContext context) {
    return Localizations.of<RecoveryLocalizations>(
      context,
      RecoveryLocalizations,
    )!;
  }

  static const LocalizationsDelegate<RecoveryLocalizations> delegate =
      _RecoveryLocalizationsDelegate();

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

  /// Heading of the page that leads the user to a recovery key or password after signing up
  ///
  /// In zh, this message translates to:
  /// **'留一把恢复密钥'**
  String get recoveryHeading;

  /// Below that heading
  ///
  /// In zh, this message translates to:
  /// **'你的消息是加密的，只有这台手机打得开。换了手机，或者手机丢了，用恢复密钥就能在新手机上接着用，找回服务器上还留着的消息，也不用逐个重新确认联系人。'**
  String get recoveryIntro;

  /// Title of the warning on that page
  ///
  /// In zh, this message translates to:
  /// **'丢了就没有别的办法'**
  String get recoveryWarningTitle;

  /// The warning on that page
  ///
  /// In zh, this message translates to:
  /// **'手机丢了，又没有恢复密钥，也没有备份文件，聊天记录就找不回来了。服务器打不开它们，做这个 App 的人也没有办法替你恢复。'**
  String get recoveryWarning;

  /// Button: the app makes a recovery key
  ///
  /// In zh, this message translates to:
  /// **'生成恢复密钥'**
  String get recoveryMakeKey;

  /// Button: the user makes up a recovery password instead
  ///
  /// In zh, this message translates to:
  /// **'改用自己想的密码'**
  String get recoveryOwnPassword;

  /// Button: goes on without either
  ///
  /// In zh, this message translates to:
  /// **'以后再说'**
  String get recoveryLater;

  /// Title of the question before going on without either
  ///
  /// In zh, this message translates to:
  /// **'先不留恢复密钥？'**
  String get recoveryLaterTitle;

  /// Text of that question; “我的” is the name of a tab
  ///
  /// In zh, this message translates to:
  /// **'以后可以在“我的”里补上。在那之前手机要是丢了，聊天记录就找不回来了。'**
  String get recoveryLaterText;

  /// Heading of the page that shows a new recovery key
  ///
  /// In zh, this message translates to:
  /// **'你的恢复密钥'**
  String get recoveryKeyHeading;

  /// Below that heading
  ///
  /// In zh, this message translates to:
  /// **'抄下来，或者存进密码管理器，放在没有这台手机也拿得到的地方。不要给别人：有了它又能登录你的账号的人，看得到你的消息。'**
  String get recoveryKeyIntro;

  /// Below the recovery key
  ///
  /// In zh, this message translates to:
  /// **'离开这一页就看不到了。以后找不到了，只要这台手机还在，就能在“我的”里换一把新的。'**
  String get recoveryKeyOnce;

  /// Heading of the page where the user makes up a recovery password
  ///
  /// In zh, this message translates to:
  /// **'设一个恢复密码'**
  String get recoveryPasswordHeading;

  /// Below that heading
  ///
  /// In zh, this message translates to:
  /// **'换手机时要输入它，所以要记得住。忘了的话，谁也帮不了你找回。几个不相干的词连起来就很好。'**
  String get recoveryPasswordIntro;

  /// Notice while the user cannot set up the recovery key or password yet
  ///
  /// In zh, this message translates to:
  /// **'还在为这个账号准备加密，连上服务器就好。好了才能完成这一步。'**
  String get recoveryNotReady;

  /// For a moment at the bottom of the screen
  ///
  /// In zh, this message translates to:
  /// **'恢复密钥设好了'**
  String get recoveryKeySet;

  /// For a moment at the bottom of the screen
  ///
  /// In zh, this message translates to:
  /// **'恢复密码设好了'**
  String get recoveryPasswordSet;

  /// Heading of the page about the recovery key that the account has.
  ///
  /// In zh, this message translates to:
  /// **'恢复密钥已经设好'**
  String get recoveryHaveKey;

  /// Heading of the page about the recovery password that the account has.
  ///
  /// In zh, this message translates to:
  /// **'恢复密码已经设好'**
  String get recoveryHavePassword;

  /// What the recovery key or password of the account is good for.
  ///
  /// In zh, this message translates to:
  /// **'换了手机，或者手机丢了，在新手机上输入它，就能接着用这个账号，找回服务器上还留着的消息。'**
  String get recoveryHaveIntro;

  /// When to replace the recovery key or password.
  ///
  /// In zh, this message translates to:
  /// **'找不到了，或者可能被别人看到过，就换一个新的。不用输入原来的；换好以后，原来的什么也打不开了。'**
  String get recoveryReplace;

  /// Button: makes another recovery key in place of the one that the account has. The dialog of the system says it, too.
  ///
  /// In zh, this message translates to:
  /// **'换一把恢复密钥'**
  String get recoveryAnotherKey;

  /// Button: sets another recovery password in place of the one that the account has. The dialog of the system says it, too.
  ///
  /// In zh, this message translates to:
  /// **'换一个恢复密码'**
  String get recoveryAnotherPassword;

  /// Button: makes a recovery key in place of the recovery password that the account has.
  ///
  /// In zh, this message translates to:
  /// **'改用恢复密钥'**
  String get recoveryToKey;

  /// Title of the page on which the encryption of the account is set up anew, with new keys, and of the buttons that lead there
  ///
  /// In zh, this message translates to:
  /// **'重新设置加密'**
  String get recoveryReset;

  /// Below recoveryReset: when to do it
  ///
  /// In zh, this message translates to:
  /// **'账号的加密密钥全部换成新的。只有两种情况要这样做：原来的带不过来了，或者可能在别人手里。做了就不能撤回。'**
  String get recoveryResetText;

  /// Heading above what recoveryReset does
  ///
  /// In zh, this message translates to:
  /// **'设置好以后'**
  String get recoveryResetAfter;

  /// Under recoveryResetAfter
  ///
  /// In zh, this message translates to:
  /// **'服务器上的旧消息打不开了'**
  String get recoveryResetMessages;

  /// Instead of recoveryResetMessages for a key identity whose encryption keys are not on this phone: its key opens the messages if the server has kept what that takes
  ///
  /// In zh, this message translates to:
  /// **'服务器上的旧消息可能打不开'**
  String get recoveryResetMessagesMay;

  /// Instead of recoveryResetMessages when this phone has the present encryption keys
  ///
  /// In zh, this message translates to:
  /// **'以前的消息照常能看'**
  String get recoveryResetMessagesStay;

  /// Below recoveryResetMessages
  ///
  /// In zh, this message translates to:
  /// **'已经在这台手机上的照常能看。'**
  String get recoveryResetMessagesText;

  /// Under recoveryResetAfter
  ///
  /// In zh, this message translates to:
  /// **'联系人要重新确认是你'**
  String get recoveryResetContacts;

  /// Below recoveryResetContacts
  ///
  /// In zh, this message translates to:
  /// **'App 会提醒他们。当面核对过的，要再见面核对一次。'**
  String get recoveryResetContactsText;

  /// Under recoveryResetAfter: the recovery key or password that the account has
  ///
  /// In zh, this message translates to:
  /// **'原来的恢复密钥作废'**
  String get recoveryResetSecret;

  /// Below recoveryResetSecret
  ///
  /// In zh, this message translates to:
  /// **'恢复密码也一样。下一步先设一个新的，再开始。'**
  String get recoveryResetSecretText;

  /// For a key identity, above recoveryResetKeyText
  ///
  /// In zh, this message translates to:
  /// **'密钥可能在别人手里？'**
  String get recoveryResetKeyTitle;

  /// For a key identity: setting up encryption anew does not keep out whoever has its key
  ///
  /// In zh, this message translates to:
  /// **'那就更换密钥，这里挡不住他：新的加密，他用你的密钥照样打得开。'**
  String get recoveryResetKeyText;

  /// Button that does it, at once and for good
  ///
  /// In zh, this message translates to:
  /// **'重新设置'**
  String get recoveryResetGo;

  /// Question before recoveryResetGo
  ///
  /// In zh, this message translates to:
  /// **'真的要重新设置吗？'**
  String get recoveryResetSure;

  /// Below recoveryResetSure
  ///
  /// In zh, this message translates to:
  /// **'联系人要重新确认是你，不能撤回。'**
  String get recoveryResetSureText;

  /// Before the user confirms once more that the account is theirs
  ///
  /// In zh, this message translates to:
  /// **'验证通过，加密密钥就马上换成新的，不能撤回。'**
  String get recoveryResetVerify;

  /// Heading: the encryption was set up anew
  ///
  /// In zh, this message translates to:
  /// **'加密重新设置好了'**
  String get recoveryResetDone;

  /// Below recoveryResetDone, for an account with a recovery key or password
  ///
  /// In zh, this message translates to:
  /// **'新的恢复密钥或者恢复密码收好，以后靠它找回消息。原来的可以扔了。'**
  String get recoveryResetDoneText;

  /// Below recoveryResetDone, for a key identity
  ///
  /// In zh, this message translates to:
  /// **'12 个词和密钥文件还是原来的，照常用。'**
  String get recoveryResetDoneKeyText;

  /// Above recoveryResetTellText
  ///
  /// In zh, this message translates to:
  /// **'告诉重要的联系人'**
  String get recoveryResetTell;

  /// After encryption was set up anew: contacts see that and cannot tell why
  ///
  /// In zh, this message translates to:
  /// **'他们会看到你的身份变了，分不清是你换的还是别人冒充。当面说一声，顺便互相扫一扫二维码。'**
  String get recoveryResetTellText;

  /// Below recoveryReset, in the list of what the account has
  ///
  /// In zh, this message translates to:
  /// **'加密密钥可能在别人手里，就换成新的'**
  String get recoveryResetRowText;

  /// Error: the user of a key identity cannot set up encryption anew, because the key was replaced at some time. Replacing it once more brings new encryption keys with it. The button for that is on the same page.
  ///
  /// In zh, this message translates to:
  /// **'这个账号换过密钥，加密不能单独重新设置。再更换一次密钥，加密密钥就跟着换成新的。'**
  String get recoveryResetReplaced;
}

class _RecoveryLocalizationsDelegate
    extends LocalizationsDelegate<RecoveryLocalizations> {
  const _RecoveryLocalizationsDelegate();

  @override
  Future<RecoveryLocalizations> load(Locale locale) {
    return SynchronousFuture<RecoveryLocalizations>(
      lookupRecoveryLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_RecoveryLocalizationsDelegate old) => false;
}

RecoveryLocalizations lookupRecoveryLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return RecoveryLocalizationsEn();
    case 'zh':
      return RecoveryLocalizationsZh();
  }

  throw FlutterError(
    'RecoveryLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
