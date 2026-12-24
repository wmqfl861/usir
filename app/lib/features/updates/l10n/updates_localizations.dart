// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'updates_localizations_en.dart';
import 'updates_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of UpdatesLocalizations
/// returned by `UpdatesLocalizations.of(context)`.
///
/// Applications need to include `UpdatesLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/updates_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: UpdatesLocalizations.localizationsDelegates,
///   supportedLocales: UpdatesLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the UpdatesLocalizations.supportedLocales
/// property.
abstract class UpdatesLocalizations {
  UpdatesLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static UpdatesLocalizations of(BuildContext context) {
    return Localizations.of<UpdatesLocalizations>(
      context,
      UpdatesLocalizations,
    )!;
  }

  static const LocalizationsDelegate<UpdatesLocalizations> delegate =
      _UpdatesLocalizationsDelegate();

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

  /// The page that says whether there is a newer version of the app, its heading while it looks, and the row under Me that opens it. Only in the Android app from the website.
  ///
  /// In zh, this message translates to:
  /// **'检查更新'**
  String get updatesTitle;

  /// While the app asks the website.
  ///
  /// In zh, this message translates to:
  /// **'正在看官网上有没有新版本'**
  String get updatesLooking;

  /// Heading once the website has said so.
  ///
  /// In zh, this message translates to:
  /// **'已经是最新的版本'**
  String get updatesNone;

  /// Below updatesNone.
  ///
  /// In zh, this message translates to:
  /// **'App 每天自己看一次，有新版本时告诉你。'**
  String get updatesNoneText;

  /// Button that asks the website once more.
  ///
  /// In zh, this message translates to:
  /// **'再看一次'**
  String get updatesLookAgain;

  /// Heading of the page when there is a newer version.
  ///
  /// In zh, this message translates to:
  /// **'有新版本'**
  String get updatesNew;

  /// What comes when the user taps updatesInstall.
  ///
  /// In zh, this message translates to:
  /// **'更新以后，聊天记录和设置都还在。下载好了，手机会问你要不要更新；第一次还会先问，是否允许 U社 安装应用。'**
  String get updatesHow;

  /// Title above the list of what is new in the version.
  ///
  /// In zh, this message translates to:
  /// **'有什么变化'**
  String get updatesNotes;

  /// Below the list of what is new. The date is like 2026年12月20日, the size like 45.2 MB.
  ///
  /// In zh, this message translates to:
  /// **'版本 {version}，{date}发布，{size}'**
  String updatesFacts(String version, String date, String size);

  /// Button that brings the version and has the phone install it.
  ///
  /// In zh, this message translates to:
  /// **'下载并安装'**
  String get updatesInstall;

  /// The same button once the version has been downloaded.
  ///
  /// In zh, this message translates to:
  /// **'安装'**
  String get updatesInstallNow;

  /// Above the line that shows how much has come.
  ///
  /// In zh, this message translates to:
  /// **'正在下载'**
  String get updatesDownloading;

  /// How much has come, such as 12 MB of 45 MB.
  ///
  /// In zh, this message translates to:
  /// **'{done}，共 {total}'**
  String updatesProgress(String done, String total);

  /// Below the line that shows how much has come.
  ///
  /// In zh, this message translates to:
  /// **'可以先去别的页面，但是不要关掉 App。下载好了，手机会问你要不要更新。'**
  String get updatesStay;

  /// Button that stops the download. What has come stays.
  ///
  /// In zh, this message translates to:
  /// **'停下'**
  String get updatesStop;

  /// The version is on the phone, but the phone has not opened what installs it.
  ///
  /// In zh, this message translates to:
  /// **'下载好了，还没有安装'**
  String get updatesReady;

  /// Below updatesReady. “Install” is updatesInstallNow.
  ///
  /// In zh, this message translates to:
  /// **'点“安装”，手机会问你要不要更新。没有反应的话，到官网下载安装包，自己装。'**
  String get updatesReadyText;

  /// Button that opens the page of the website in the browser.
  ///
  /// In zh, this message translates to:
  /// **'打开官网的下载页'**
  String get updatesWebsite;

  /// Heading of the page when the app on this phone is too old to go on with.
  ///
  /// In zh, this message translates to:
  /// **'先更新，再接着用'**
  String get updatesTooOld;

  /// Below updatesTooOld.
  ///
  /// In zh, this message translates to:
  /// **'手机上的这个版本太旧了：可能收发不了消息，也可能有已经修好的安全问题。'**
  String get updatesTooOldText;

  /// Button that puts the update off.
  ///
  /// In zh, this message translates to:
  /// **'以后再说'**
  String get updatesLater;

  /// Heading when the system of the phone is too old for the newer version.
  ///
  /// In zh, this message translates to:
  /// **'新版本在这台手机上装不了'**
  String get updatesNotHere;

  /// Below updatesNotHere. The number of Android is like 12.
  ///
  /// In zh, this message translates to:
  /// **'新版本 {version} 要安卓 {android} 或更新的系统。现在这个版本可以接着用。'**
  String updatesNotHereText(String version, String android);

  /// Below updatesNotHere when the app on this phone is also too old to go on with. The page is the one for moving messages to another phone.
  ///
  /// In zh, this message translates to:
  /// **'新版本 {version} 要安卓 {android} 或更新的系统，手机上的这个版本又太旧了：可能收发不了消息，也可能有已经修好的安全问题。最好换一台手机用。换之前先在“我的”里打开“{page}”，把聊天记录带过去。'**
  String updatesStuckText(String version, String android, String page);

  /// Button that closes the page when the phone cannot have the newer version.
  ///
  /// In zh, this message translates to:
  /// **'知道了'**
  String get updatesGoOn;

  /// What the website has is not signed by the project, or it is broken.
  ///
  /// In zh, this message translates to:
  /// **'官网给的版本信息不对，App 没有采用。过一阵再试。'**
  String get updatesListRefused;

  /// The download did not pass the check.
  ///
  /// In zh, this message translates to:
  /// **'下载到的安装包不是 U社 发布的那一个，已经删掉，什么也没有装。过一阵再试，不要装别处来的安装包。'**
  String get updatesPackageRefused;

  /// Line under the title of the first tab. A tap opens the page.
  ///
  /// In zh, this message translates to:
  /// **'有新版本 {version}，可以更新了'**
  String updatesStrip(String version);

  /// The same line when the app on this phone is too old to go on with.
  ///
  /// In zh, this message translates to:
  /// **'这个版本太旧了，可能收发不了消息'**
  String get updatesStripTooOld;

  /// After updatesTitle in the row under Me, when there is a newer version.
  ///
  /// In zh, this message translates to:
  /// **'有新版本'**
  String get updatesNewShort;
}

class _UpdatesLocalizationsDelegate
    extends LocalizationsDelegate<UpdatesLocalizations> {
  const _UpdatesLocalizationsDelegate();

  @override
  Future<UpdatesLocalizations> load(Locale locale) {
    return SynchronousFuture<UpdatesLocalizations>(
      lookupUpdatesLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_UpdatesLocalizationsDelegate old) => false;
}

UpdatesLocalizations lookupUpdatesLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return UpdatesLocalizationsEn();
    case 'zh':
      return UpdatesLocalizationsZh();
  }

  throw FlutterError(
    'UpdatesLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
