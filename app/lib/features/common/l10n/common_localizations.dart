// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'common_localizations_en.dart';
import 'common_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of CommonLocalizations
/// returned by `CommonLocalizations.of(context)`.
///
/// Applications need to include `CommonLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/common_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: CommonLocalizations.localizationsDelegates,
///   supportedLocales: CommonLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the CommonLocalizations.supportedLocales
/// property.
abstract class CommonLocalizations {
  CommonLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static CommonLocalizations of(BuildContext context) {
    return Localizations.of<CommonLocalizations>(context, CommonLocalizations)!;
  }

  static const LocalizationsDelegate<CommonLocalizations> delegate =
      _CommonLocalizationsDelegate();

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

  /// The app's name, as the system shows it in the list of recent apps.
  ///
  /// In zh, this message translates to:
  /// **'U社'**
  String get commonAppName;

  /// What screen readers say while a page waits for its content.
  ///
  /// In zh, this message translates to:
  /// **'正在加载'**
  String get commonLoading;

  /// Button that tries again what failed.
  ///
  /// In zh, this message translates to:
  /// **'重试'**
  String get commonRetry;

  /// Button that goes on to the next step.
  ///
  /// In zh, this message translates to:
  /// **'下一步'**
  String get commonNext;

  /// Button that ends a series of steps.
  ///
  /// In zh, this message translates to:
  /// **'完成'**
  String get commonDone;

  /// Shown for a moment after something was copied to the clipboard.
  ///
  /// In zh, this message translates to:
  /// **'已复制'**
  String get commonCopied;

  /// Button in a password field: shows what was typed.
  ///
  /// In zh, this message translates to:
  /// **'显示'**
  String get commonShowSecret;

  /// Button in a password field: hides what was typed.
  ///
  /// In zh, this message translates to:
  /// **'隐藏'**
  String get commonHideSecret;

  /// What screen readers say for the dots that show the progress through a series of steps.
  ///
  /// In zh, this message translates to:
  /// **'第 {step} 步，共 {count} 步'**
  String commonStep(int step, int count);

  /// When something happened, in a list.
  ///
  /// In zh, this message translates to:
  /// **'昨天'**
  String get commonYesterday;

  /// How long to wait; goes into the texts about waiting.
  ///
  /// In zh, this message translates to:
  /// **'{count} 秒'**
  String commonWaitSeconds(int count);

  /// How long to wait; goes into the texts about waiting.
  ///
  /// In zh, this message translates to:
  /// **'{count} 分钟'**
  String commonWaitMinutes(int count);

  /// How long to wait; goes into the texts about waiting.
  ///
  /// In zh, this message translates to:
  /// **'{count} 小时'**
  String commonWaitHours(int count);

  /// How long to wait; goes into the texts about waiting.
  ///
  /// In zh, this message translates to:
  /// **'{count} 天'**
  String commonWaitDays(int count);

  /// Error: no network, or the server did not answer.
  ///
  /// In zh, this message translates to:
  /// **'连不上服务器。请检查网络，再试一次。'**
  String get commonErrorNetwork;

  /// Error: the server's certificate is not good at the time that the phone has. Either the phone's date is wrong or the certificate has expired; the app cannot tell which.
  ///
  /// In zh, this message translates to:
  /// **'连不上服务器。请看看手机的日期和时间对不对。要是没有错，就是服务器的证书过期了，请过一会儿再试。'**
  String get commonErrorCertificateDate;

  /// Error: the server answered that it cannot serve now.
  ///
  /// In zh, this message translates to:
  /// **'服务器暂时不能处理，请稍后再试。'**
  String get commonErrorUnavailable;

  /// Error: the server answered that it cannot serve now. The placeholder is one of the commonWait texts.
  ///
  /// In zh, this message translates to:
  /// **'服务器暂时不能处理，请 {wait}后再试。'**
  String commonErrorUnavailableWait(String wait);

  /// Error: the server limits how often this may be done.
  ///
  /// In zh, this message translates to:
  /// **'操作太频繁了，请稍后再试。'**
  String get commonErrorRateLimited;

  /// Error: the server limits how often this may be done. The placeholder is one of the commonWait texts.
  ///
  /// In zh, this message translates to:
  /// **'操作太频繁了，请 {wait}后再试。'**
  String commonErrorRateLimitedWait(String wait);

  /// Error: the session ended.
  ///
  /// In zh, this message translates to:
  /// **'登录已经失效，请重新登录。'**
  String get commonErrorUnauthorized;

  /// Error: the account has no right to do this.
  ///
  /// In zh, this message translates to:
  /// **'这个账号不能这样做。'**
  String get commonErrorForbidden;

  /// Error: the operator of the user's server has suspended the account, and this is one of the things that it cannot do meanwhile.
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者暂停了你的账号，现在不能这样做。'**
  String get commonErrorSuspended;

  /// Error: the thing asked for does not exist (any more).
  ///
  /// In zh, this message translates to:
  /// **'没有找到，可能已经被删除。'**
  String get commonErrorNotFound;

  /// Error: the request does not fit the current state.
  ///
  /// In zh, this message translates to:
  /// **'情况有变化，没有成功。请看过现在的状态再试。'**
  String get commonErrorConflict;

  /// Error: the input is invalid.
  ///
  /// In zh, this message translates to:
  /// **'填写的内容不符合要求，请检查后再试。'**
  String get commonErrorInvalidInput;

  /// Error: this version of the app or its core library cannot do this.
  ///
  /// In zh, this message translates to:
  /// **'这个版本的 App 还不支持，请更新后再试。'**
  String get commonErrorUnsupported;

  /// Shown where an operation the user cancelled ends as an error.
  ///
  /// In zh, this message translates to:
  /// **'已取消。'**
  String get commonErrorCancelled;

  /// Error: the operation did not finish in time.
  ///
  /// In zh, this message translates to:
  /// **'等了太久没有结果。请再试一次。'**
  String get commonErrorTimeout;

  /// Error: this phone sends and receives nothing for now, and what needs the server cannot be done: messages are coming in or going to a new phone, everything is on that phone and it has not started to use the account yet, or the app has just logged in anew.
  ///
  /// In zh, this message translates to:
  /// **'这台手机暂时不收发消息，所以现在做不了。要是聊天记录已经传到新手机，请去那边做；不然就过一会儿再试。'**
  String get commonErrorResting;

  /// Error: a bug. The placeholder is the error code, for a report to the developers.
  ///
  /// In zh, this message translates to:
  /// **'App 出错了，请再试一次。错误代码：{code}'**
  String commonErrorInternal(String code);

  /// Error: no space left on the phone.
  ///
  /// In zh, this message translates to:
  /// **'手机的存储空间不够了，这次什么也没有保存。请先清理出一些空间。'**
  String get commonErrorStorageFull;

  /// Error: the local archive cannot be opened because its key is missing.
  ///
  /// In zh, this message translates to:
  /// **'手机上有聊天记录，但是打开它的密钥不在了，常见的原因是记录从另一台手机复制过来。记录没有改动，也没有删除。可以用备份文件或恢复密钥找回。'**
  String get commonErrorArchiveKeyMissing;

  /// Error: the local archive, or a part of it, is damaged.
  ///
  /// In zh, this message translates to:
  /// **'手机上的聊天记录有一部分读不出来，文件可能损坏了。其余的记录没有改动。'**
  String get commonErrorArchiveUnreadable;

  /// Error: a newer version of the app wrote the local archive.
  ///
  /// In zh, this message translates to:
  /// **'手机上的聊天记录是更新版本的 App 写的，这个版本打不开。请更新 App，记录没有改动。'**
  String get commonErrorArchiveTooNew;

  /// Error: another process kept the local archive locked.
  ///
  /// In zh, this message translates to:
  /// **'聊天记录正在被占用，这次没有保存。请再试一次。'**
  String get commonErrorArchiveBusy;

  /// Error: a secret can only be read while the phone is unlocked.
  ///
  /// In zh, this message translates to:
  /// **'刚才手机锁着，读不到存在手机里的密钥。请再试一次。'**
  String get commonErrorPhoneLocked;

  /// Error: a secret in the phone's secure storage is lost for good.
  ///
  /// In zh, this message translates to:
  /// **'存在这台手机里的一把密钥坏了，再试也读不出来。聊天记录可以用备份文件或恢复密钥找回。'**
  String get commonErrorSecretLost;

  /// Error: the server of somebody else does not answer the user's own, so nothing can be said about that account; or there is no server of that name.
  ///
  /// In zh, this message translates to:
  /// **'对方的服务器现在没有回应。请过一会儿再试，也看看账号 ID 有没有写错。'**
  String get commonErrorOtherServer;

  /// Title of the dialog with the address of a web page that this phone cannot open.
  ///
  /// In zh, this message translates to:
  /// **'手机上没有能打开网页的 App，请用别的设备打开这个地址'**
  String get commonNoBrowser;

  /// Button that opens the app's page in the settings of the phone, where the user gives it a permission
  ///
  /// In zh, this message translates to:
  /// **'打开手机的设置'**
  String get commonOpenSettings;

  /// After commonOpenSettings, when the settings did not open
  ///
  /// In zh, this message translates to:
  /// **'打不开手机的设置，请自己到设置里找到 U社。'**
  String get commonNoSettings;

  /// The phone could not write a file, though there is room for it: a copy that the user wants to keep somewhere, for example on a memory card.
  ///
  /// In zh, this message translates to:
  /// **'文件没有存成。再试一次，或者换个地方存。'**
  String get commonErrorFileNotWritten;

  /// Title of a note with nothing but what the operator of a server or of the public directory wrote to the user, about the suspension of the account, for example, or about a community of theirs: these words are not the app's own
  ///
  /// In zh, this message translates to:
  /// **'运营者写给你的话'**
  String get commonOperatorWords;

  /// The app's own words above everything that the operator of a server or of the public directory wrote: commonOperatorWords, and the server announcements. Somebody else may have got into the operator's account and ask for these
  ///
  /// In zh, this message translates to:
  /// **'运营者用不着你的 12 个词、密钥文件、恢复密钥、恢复密码、登录保护口令和验证码。谁来要，都不要给。'**
  String get commonOperatorNeeds;
}

class _CommonLocalizationsDelegate
    extends LocalizationsDelegate<CommonLocalizations> {
  const _CommonLocalizationsDelegate();

  @override
  Future<CommonLocalizations> load(Locale locale) {
    return SynchronousFuture<CommonLocalizations>(
      lookupCommonLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_CommonLocalizationsDelegate old) => false;
}

CommonLocalizations lookupCommonLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return CommonLocalizationsEn();
    case 'zh':
      return CommonLocalizationsZh();
  }

  throw FlutterError(
    'CommonLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
