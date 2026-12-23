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

  /// Shown on the Me page until the core library reports the session state.
  ///
  /// In zh, this message translates to:
  /// **'正在读取账号状态'**
  String get meSessionLoading;

  /// Session state: no account on this device.
  ///
  /// In zh, this message translates to:
  /// **'未登录'**
  String get meSignedOut;

  /// Session state: logged in. The placeholder is the account ID.
  ///
  /// In zh, this message translates to:
  /// **'已登录：{userId}'**
  String meSignedIn(String userId);

  /// Session state: logged in on this device, waiting for the old device to hand over.
  ///
  /// In zh, this message translates to:
  /// **'正在接管，等待旧设备确认'**
  String get meTakeoverPending;

  /// Session state: the account can be read but not used to send, for example after a login on another device.
  ///
  /// In zh, this message translates to:
  /// **'只读：这台设备不能再发送'**
  String get meReadOnly;

  /// Session state: the messages stored on this device cannot be opened.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上的聊天记录打不开'**
  String get meArchiveUnavailable;

  /// The version of the core library, at the bottom of the Me page.
  ///
  /// In zh, this message translates to:
  /// **'核心库 {version}'**
  String meCoreVersion(String version);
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
