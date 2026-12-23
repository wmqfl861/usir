// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'backup_localizations_en.dart';
import 'backup_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of BackupLocalizations
/// returned by `BackupLocalizations.of(context)`.
///
/// Applications need to include `BackupLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/backup_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: BackupLocalizations.localizationsDelegates,
///   supportedLocales: BackupLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the BackupLocalizations.supportedLocales
/// property.
abstract class BackupLocalizations {
  BackupLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static BackupLocalizations of(BuildContext context) {
    return Localizations.of<BackupLocalizations>(context, BackupLocalizations)!;
  }

  static const LocalizationsDelegate<BackupLocalizations> delegate =
      _BackupLocalizationsDelegate();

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

  /// Opens the system’s dialog to choose a file
  ///
  /// In zh, this message translates to:
  /// **'选文件'**
  String get backupPickFile;

  /// Below the name of the file that the user has chosen; a tap opens the dialog again
  ///
  /// In zh, this message translates to:
  /// **'点一下，换别的文件'**
  String get backupPickAnother;

  /// Label of the field for the password of a file that exists
  ///
  /// In zh, this message translates to:
  /// **'文件的密码'**
  String get backupPassword;

  /// Label of the field for a password that the user makes up
  ///
  /// In zh, this message translates to:
  /// **'密码'**
  String get backupNewPassword;

  /// Below that field, until the password will do
  ///
  /// In zh, this message translates to:
  /// **'至少 12 个字符'**
  String get backupNewPasswordHint;

  /// Below that field, once the password will do
  ///
  /// In zh, this message translates to:
  /// **'这个密码可以用'**
  String get backupNewPasswordFine;

  /// Error below that field
  ///
  /// In zh, this message translates to:
  /// **'太好猜了：不要只用数字，也不要只用一两个字符'**
  String get backupNewPasswordSimple;

  /// Label of the field for the same password once more
  ///
  /// In zh, this message translates to:
  /// **'再输一遍'**
  String get backupNewPasswordAgain;

  /// Error below that field
  ///
  /// In zh, this message translates to:
  /// **'和上面的不一样'**
  String get backupNewPasswordDiffers;

  /// Button: the app makes up a password
  ///
  /// In zh, this message translates to:
  /// **'替我生成一个'**
  String get backupGenerate;

  /// Above the password that the app has made up
  ///
  /// In zh, this message translates to:
  /// **'你的密码'**
  String get backupGeneratedTitle;

  /// Below the password that the app has made up
  ///
  /// In zh, this message translates to:
  /// **'抄下来，或者存进密码管理器。离开这一页就看不到了。'**
  String get backupGeneratedHint;

  /// Button: the app makes up another password
  ///
  /// In zh, this message translates to:
  /// **'换一个'**
  String get backupGenerateAnother;

  /// Button: goes back to the fields for a password of the user’s own
  ///
  /// In zh, this message translates to:
  /// **'自己想一个'**
  String get backupOwnPassword;

  /// Label of a field: the user types the end of the password that the app has made up, to show that they have kept it
  ///
  /// In zh, this message translates to:
  /// **'输入最后 {count} 个字符，确认已经记下'**
  String backupTypeBack(int count);

  /// Error: the file is no backup file and no key file
  ///
  /// In zh, this message translates to:
  /// **'这不是这个 App 存的文件。请重新选一个。'**
  String get backupErrorNotABackup;

  /// Error when opening a file
  ///
  /// In zh, this message translates to:
  /// **'密码不对。确定没有输错的话，就是文件坏了。'**
  String get backupErrorWrongPassword;

  /// Error when opening a file
  ///
  /// In zh, this message translates to:
  /// **'文件坏了或者不完整，读不出来。'**
  String get backupErrorDamaged;

  /// Error when opening a file
  ///
  /// In zh, this message translates to:
  /// **'这个文件是更新版本的 App 存的。请更新 App 再打开。'**
  String get backupErrorNewer;

  /// Error: the file is a backup without the key of a key identity
  ///
  /// In zh, this message translates to:
  /// **'这个文件里没有密钥身份的密钥。'**
  String get backupErrorNoKey;

  /// Error when writing a file
  ///
  /// In zh, this message translates to:
  /// **'这个密码太好猜了，请换一个。'**
  String get backupErrorWeak;

  /// The phone could not read the file that the user chose.
  ///
  /// In zh, this message translates to:
  /// **'这个文件读不出来。它要是在网盘里，先下载到手机上再选。'**
  String get backupErrorUnreadable;

  /// The new recovery password is the one that the account has now
  ///
  /// In zh, this message translates to:
  /// **'这是现在用着的恢复密码，要换一个新的。'**
  String get backupErrorSecretReused;
}

class _BackupLocalizationsDelegate
    extends LocalizationsDelegate<BackupLocalizations> {
  const _BackupLocalizationsDelegate();

  @override
  Future<BackupLocalizations> load(Locale locale) {
    return SynchronousFuture<BackupLocalizations>(
      lookupBackupLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_BackupLocalizationsDelegate old) => false;
}

BackupLocalizations lookupBackupLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return BackupLocalizationsEn();
    case 'zh':
      return BackupLocalizationsZh();
  }

  throw FlutterError(
    'BackupLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
