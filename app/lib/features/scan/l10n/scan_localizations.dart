// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'scan_localizations_en.dart';
import 'scan_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of ScanLocalizations
/// returned by `ScanLocalizations.of(context)`.
///
/// Applications need to include `ScanLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/scan_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: ScanLocalizations.localizationsDelegates,
///   supportedLocales: ScanLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the ScanLocalizations.supportedLocales
/// property.
abstract class ScanLocalizations {
  ScanLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static ScanLocalizations of(BuildContext context) {
    return Localizations.of<ScanLocalizations>(context, ScanLocalizations)!;
  }

  static const LocalizationsDelegate<ScanLocalizations> delegate =
      _ScanLocalizationsDelegate();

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

  /// Title of the page that scans QR codes, and the button that opens it.
  ///
  /// In zh, this message translates to:
  /// **'扫一扫'**
  String get scanTitle;

  /// Below the picture of the camera on the page that scans QR codes, also when there is no picture.
  ///
  /// In zh, this message translates to:
  /// **'扫别人或者社群的二维码，也可以粘贴他们的链接。'**
  String get scanHint;

  /// What screen readers say for the picture of the camera.
  ///
  /// In zh, this message translates to:
  /// **'相机的画面，正在找二维码'**
  String get scanPicture;

  /// In place of the picture of the camera: the user does not let the app use the camera.
  ///
  /// In zh, this message translates to:
  /// **'U社 还不能使用相机'**
  String get scanNotAllowedTitle;

  /// Why the app needs the camera, and what it does with the picture.
  ///
  /// In zh, this message translates to:
  /// **'扫二维码要用相机，请在手机的设置里允许。画面只用来找二维码，不保存，也不发给任何人。'**
  String get scanNotAllowedText;

  /// Button that opens the page of the phone's settings about this app.
  ///
  /// In zh, this message translates to:
  /// **'打开手机的设置'**
  String get scanOpenSettings;

  /// Shown for a moment when the phone did not open its settings.
  ///
  /// In zh, this message translates to:
  /// **'打不开手机的设置，请自己到设置里找到 U社。'**
  String get scanNoSettings;

  /// In place of the picture of the camera: it does not start.
  ///
  /// In zh, this message translates to:
  /// **'相机打不开'**
  String get scanBusyTitle;

  /// Why the camera may not start.
  ///
  /// In zh, this message translates to:
  /// **'可能有别的 App 正在用它。关掉那个 App，再试一次。'**
  String get scanBusyText;

  /// In place of the picture of the camera: the phone has none.
  ///
  /// In zh, this message translates to:
  /// **'这部手机没有能用的相机'**
  String get scanMissingTitle;

  /// What to do on a phone without a camera.
  ///
  /// In zh, this message translates to:
  /// **'请对方把链接发给你，点开或者粘贴都可以。'**
  String get scanMissingText;

  /// Button on the page that scans QR codes: opens a link from the clipboard instead.
  ///
  /// In zh, this message translates to:
  /// **'粘贴链接'**
  String get scanPaste;

  /// Shown for a moment when the clipboard has no text.
  ///
  /// In zh, this message translates to:
  /// **'剪贴板里没有文字'**
  String get scanNothingToPaste;

  /// Title of a dialog: the app has no use for the QR code or link. from is code or link.
  ///
  /// In zh, this message translates to:
  /// **'{from, select, code{这不是 U社 的二维码} other{这不是 U社 的链接}}'**
  String scanUnknownTitle(String from);

  /// Which QR codes and links the app opens.
  ///
  /// In zh, this message translates to:
  /// **'这里能打开的是别人和社群的二维码和链接，还有网页地址。'**
  String get scanUnknownText;

  /// Title of a dialog: the QR code or link is one of the app, but something in it is missing or wrong. from is code or link.
  ///
  /// In zh, this message translates to:
  /// **'{from, select, code{这个二维码不完整} other{这个链接不完整}}'**
  String scanMalformedTitle(String from);

  /// What to do about a QR code or link that is not complete.
  ///
  /// In zh, this message translates to:
  /// **'请对方在 U社 里重新打开二维码，或者重新复制一次链接。'**
  String get scanMalformedText;

  /// Title of a dialog: the user scanned the QR code that a new phone shows, in the wrong place.
  ///
  /// In zh, this message translates to:
  /// **'这是换手机用的二维码'**
  String get scanMigrationTitle;

  /// Where to scan the QR code of a new phone.
  ///
  /// In zh, this message translates to:
  /// **'请在旧手机的迁移页面里扫码。'**
  String get scanMigrationText;

  /// Title of a dialog that shows a web address before the browser opens it.
  ///
  /// In zh, this message translates to:
  /// **'要打开这个网页吗？'**
  String get scanWebTitle;

  /// In the dialog about a web address, above the address.
  ///
  /// In zh, this message translates to:
  /// **'先看清楚是不是你要去的网站。'**
  String get scanWebText;

  /// Button that opens a web address in the browser.
  ///
  /// In zh, this message translates to:
  /// **'打开网页'**
  String get scanWebOpen;

  /// Title of a dialog: the QR code or link leads to a community, which this version of the app does not open yet.
  ///
  /// In zh, this message translates to:
  /// **'这是一个社群'**
  String get scanCommunityTitle;
}

class _ScanLocalizationsDelegate
    extends LocalizationsDelegate<ScanLocalizations> {
  const _ScanLocalizationsDelegate();

  @override
  Future<ScanLocalizations> load(Locale locale) {
    return SynchronousFuture<ScanLocalizations>(
      lookupScanLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_ScanLocalizationsDelegate old) => false;
}

ScanLocalizations lookupScanLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return ScanLocalizationsEn();
    case 'zh':
      return ScanLocalizationsZh();
  }

  throw FlutterError(
    'ScanLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
