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
