// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'pictures_localizations_en.dart';
import 'pictures_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of PicturesLocalizations
/// returned by `PicturesLocalizations.of(context)`.
///
/// Applications need to include `PicturesLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/pictures_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: PicturesLocalizations.localizationsDelegates,
///   supportedLocales: PicturesLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the PicturesLocalizations.supportedLocales
/// property.
abstract class PicturesLocalizations {
  PicturesLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static PicturesLocalizations of(BuildContext context) {
    return Localizations.of<PicturesLocalizations>(
      context,
      PicturesLocalizations,
    )!;
  }

  static const LocalizationsDelegate<PicturesLocalizations> delegate =
      _PicturesLocalizationsDelegate();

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

  /// Title of the page on which the user cuts a picture of theirs to a square, for the picture of an account or a community
  ///
  /// In zh, this message translates to:
  /// **'选取要显示的部分'**
  String get picturesCut;

  /// Below the picture. The kind is person for the picture of an account, which is round, and community for one with corners.
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, person{拖动图片，或者放大，让圆圈里是你要的部分。} other{拖动图片，或者放大，让方框里是你要的部分。}}'**
  String picturesCutText(String kind);

  /// Read out for the picture itself
  ///
  /// In zh, this message translates to:
  /// **'选好的图片'**
  String get picturesChosen;

  /// Read out for the slider that makes the picture larger
  ///
  /// In zh, this message translates to:
  /// **'放大'**
  String get picturesZoom;

  /// Button below picturesCutText
  ///
  /// In zh, this message translates to:
  /// **'用这张图片'**
  String get picturesUse;

  /// Title of a dialog: the file that the user chose is no picture, or a damaged one
  ///
  /// In zh, this message translates to:
  /// **'这张图片打不开'**
  String get picturesUnreadable;

  /// Below picturesUnreadable
  ///
  /// In zh, this message translates to:
  /// **'换一张试试，比如用手机拍的照片。'**
  String get picturesUnreadableText;

  /// Title of a dialog: the file of the picture is larger than the app takes
  ///
  /// In zh, this message translates to:
  /// **'这张图片太大了'**
  String get picturesTooLarge;

  /// Below picturesTooLarge
  ///
  /// In zh, this message translates to:
  /// **'换一张小一些的。'**
  String get picturesTooLargeText;
}

class _PicturesLocalizationsDelegate
    extends LocalizationsDelegate<PicturesLocalizations> {
  const _PicturesLocalizationsDelegate();

  @override
  Future<PicturesLocalizations> load(Locale locale) {
    return SynchronousFuture<PicturesLocalizations>(
      lookupPicturesLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_PicturesLocalizationsDelegate old) => false;
}

PicturesLocalizations lookupPicturesLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return PicturesLocalizationsEn();
    case 'zh':
      return PicturesLocalizationsZh();
  }

  throw FlutterError(
    'PicturesLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
