// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'communities_localizations_en.dart';
import 'communities_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of CommunitiesLocalizations
/// returned by `CommunitiesLocalizations.of(context)`.
///
/// Applications need to include `CommunitiesLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/communities_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: CommunitiesLocalizations.localizationsDelegates,
///   supportedLocales: CommunitiesLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the CommunitiesLocalizations.supportedLocales
/// property.
abstract class CommunitiesLocalizations {
  CommunitiesLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static CommunitiesLocalizations of(BuildContext context) {
    return Localizations.of<CommunitiesLocalizations>(
      context,
      CommunitiesLocalizations,
    )!;
  }

  static const LocalizationsDelegate<CommunitiesLocalizations> delegate =
      _CommunitiesLocalizationsDelegate();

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

  /// Label of the Communities tab in the bottom navigation bar.
  ///
  /// In zh, this message translates to:
  /// **'社群'**
  String get communitiesTab;

  /// Title of the Communities page.
  ///
  /// In zh, this message translates to:
  /// **'社群'**
  String get communitiesTitle;

  /// Shown on the Communities page while the account belongs to no community.
  ///
  /// In zh, this message translates to:
  /// **'还没有加入社群'**
  String get communitiesEmpty;
}

class _CommunitiesLocalizationsDelegate
    extends LocalizationsDelegate<CommunitiesLocalizations> {
  const _CommunitiesLocalizationsDelegate();

  @override
  Future<CommunitiesLocalizations> load(Locale locale) {
    return SynchronousFuture<CommunitiesLocalizations>(
      lookupCommunitiesLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_CommunitiesLocalizationsDelegate old) => false;
}

CommunitiesLocalizations lookupCommunitiesLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return CommunitiesLocalizationsEn();
    case 'zh':
      return CommunitiesLocalizationsZh();
  }

  throw FlutterError(
    'CommunitiesLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
