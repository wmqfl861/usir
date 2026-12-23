// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'measure_localizations_en.dart';
import 'measure_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of MeasureLocalizations
/// returned by `MeasureLocalizations.of(context)`.
///
/// Applications need to include `MeasureLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/measure_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: MeasureLocalizations.localizationsDelegates,
///   supportedLocales: MeasureLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the MeasureLocalizations.supportedLocales
/// property.
abstract class MeasureLocalizations {
  MeasureLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static MeasureLocalizations of(BuildContext context) {
    return Localizations.of<MeasureLocalizations>(
      context,
      MeasureLocalizations,
    )!;
  }

  static const LocalizationsDelegate<MeasureLocalizations> delegate =
      _MeasureLocalizationsDelegate();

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

  /// Title of the first page of the measuring app.
  ///
  /// In zh, this message translates to:
  /// **'测量'**
  String get measureTitle;

  /// Explains the measuring app to a tester, at the top of its first page.
  ///
  /// In zh, this message translates to:
  /// **'这个 App 只用来测量，不能聊天。结果只留在这台手机上，由你自己分享出去，里面没有消息内容、账号和 IP 地址。'**
  String get measureAbout;

  /// Heading above the measurements.
  ///
  /// In zh, this message translates to:
  /// **'测什么'**
  String get measureTests;

  /// A measurement: the way from the phone to the server. Also the title of its page.
  ///
  /// In zh, this message translates to:
  /// **'连接测试服务器'**
  String get measureConnection;

  /// What the measurement of the connection is for.
  ///
  /// In zh, this message translates to:
  /// **'在你的网络上能不能连上、要多久。约 5 分钟'**
  String get measureConnectionAbout;

  /// A measurement: the archive of messages on the phone. Also the title of its page.
  ///
  /// In zh, this message translates to:
  /// **'手机上的聊天记录'**
  String get measureArchive;

  /// What the measurement of the archive is for.
  ///
  /// In zh, this message translates to:
  /// **'存有一百万条消息时，这台手机打开和翻看有多快。约 15 分钟'**
  String get measureArchiveAbout;

  /// A measurement: how smoothly a conversation of ten thousand messages scrolls.
  ///
  /// In zh, this message translates to:
  /// **'滚动很长的聊天'**
  String get measureScrolling;

  /// What the measurement of scrolling is for. Its result is not kept here: the tester copies it on its page.
  ///
  /// In zh, this message translates to:
  /// **'翻一万条消息时画面流不流畅。约 4 分钟，结果在测完的那一页上复制'**
  String get measureScrollingAbout;

  /// Heading above the files with results, and above the results of one measurement.
  ///
  /// In zh, this message translates to:
  /// **'结果'**
  String get measureResults;

  /// Shown where the files with results would be.
  ///
  /// In zh, this message translates to:
  /// **'还没有结果'**
  String get measureNoResults;

  /// How many results are in a file.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条'**
  String measureResultCount(int count);

  /// Heading above the model and the system of the phone.
  ///
  /// In zh, this message translates to:
  /// **'这台手机'**
  String get measurePhone;

  /// Name of the row with the model of the phone.
  ///
  /// In zh, this message translates to:
  /// **'型号'**
  String get measureModel;

  /// Name of the row with the system of the phone and its version.
  ///
  /// In zh, this message translates to:
  /// **'系统'**
  String get measureSystem;

  /// Name of the row with the version of the system kernel.
  ///
  /// In zh, this message translates to:
  /// **'内核'**
  String get measureKernel;

  /// Label of the field for the address of the server to measure.
  ///
  /// In zh, this message translates to:
  /// **'服务器地址'**
  String get measureServer;

  /// What the address of the server looks like.
  ///
  /// In zh, this message translates to:
  /// **'以 https:// 开头'**
  String get measureServerHelper;

  /// Label of the field in which testers describe their network.
  ///
  /// In zh, this message translates to:
  /// **'网络'**
  String get measureNetwork;

  /// What to type into the field for the network.
  ///
  /// In zh, this message translates to:
  /// **'运营商、网络和城市，例如 移动-5G-广州。换了网络就改一下'**
  String get measureNetworkHelper;

  /// How to measure the connection.
  ///
  /// In zh, this message translates to:
  /// **'一共测 10 轮，每轮隔 30 秒，约 5 分钟。测的时候不要离开这个 App，也不要开 VPN。'**
  String get measureConnectionHow;

  /// Button that starts a measurement.
  ///
  /// In zh, this message translates to:
  /// **'开始测量'**
  String get measureStart;

  /// Button that stops a measurement.
  ///
  /// In zh, this message translates to:
  /// **'停止'**
  String get measureStop;

  /// Name of the progress bar while something is measured.
  ///
  /// In zh, this message translates to:
  /// **'正在测量'**
  String get measureRunning;

  /// How many rounds of a measurement are done.
  ///
  /// In zh, this message translates to:
  /// **'{done} / {total} 轮'**
  String measureRounds(int done, int total);

  /// Question when the user leaves the page while something is measured.
  ///
  /// In zh, this message translates to:
  /// **'停止测量并离开？'**
  String get measureLeave;

  /// What happens when the user stops measuring a connection.
  ///
  /// In zh, this message translates to:
  /// **'已经测到的结果会留下。'**
  String get measureLeaveConnection;

  /// What happens when the user stops filling an archive.
  ///
  /// In zh, this message translates to:
  /// **'写了一半的消息会删掉，下次从头开始。'**
  String get measureLeaveArchive;

  /// Shown when a measurement has ended.
  ///
  /// In zh, this message translates to:
  /// **'结果存好了。请分享给我们。'**
  String get measureSaved;

  /// Button that hands a file with results to another app.
  ///
  /// In zh, this message translates to:
  /// **'分享'**
  String get measureShare;

  /// Button that deletes a file with results.
  ///
  /// In zh, this message translates to:
  /// **'删除'**
  String get measureDelete;

  /// Question before a file with results is deleted.
  ///
  /// In zh, this message translates to:
  /// **'删除这份结果？'**
  String get measureDeleteAsk;

  /// What deleting a file with results means.
  ///
  /// In zh, this message translates to:
  /// **'没有分享出去的话，就找不回来了。'**
  String get measureDeleteText;

  /// How to measure the archive.
  ///
  /// In zh, this message translates to:
  /// **'先写入编造的消息，再像平常那样打开和翻看。中间要把 App 关掉、再打开一次。不会读到也不会改动你自己的聊天记录。'**
  String get measureArchiveHow;

  /// Heading above the choices for the size of the archive.
  ///
  /// In zh, this message translates to:
  /// **'写入多少条消息'**
  String get measureArchiveSize;

  /// The size of the archive that the requirement is about.
  ///
  /// In zh, this message translates to:
  /// **'一百万条'**
  String get measureArchiveMillion;

  /// What an archive with a million messages needs.
  ///
  /// In zh, this message translates to:
  /// **'需要 1.4 GB 空间，写入约 5 到 10 分钟'**
  String get measureArchiveMillionAbout;

  /// The smaller size of the archive.
  ///
  /// In zh, this message translates to:
  /// **'十万条'**
  String get measureArchiveTenth;

  /// When to take the smaller archive, and what it needs.
  ///
  /// In zh, this message translates to:
  /// **'手机空间不够时用，需要 320 MB'**
  String get measureArchiveTenthAbout;

  /// Name of the progress bar while the archive is filled.
  ///
  /// In zh, this message translates to:
  /// **'正在写入消息'**
  String get measureFilling;

  /// How many messages are written.
  ///
  /// In zh, this message translates to:
  /// **'{done} / {total} 条'**
  String measureFilled(String done, String total);

  /// What to do after the first half of measuring the archive. After a new start of the phone nothing of the archive is in memory any more, as for an app that was not used for long.
  ///
  /// In zh, this message translates to:
  /// **'消息写好了。请重启手机，再打开这个 App，回到这一页接着测。'**
  String get measureRestart;

  /// Shown when the app has started again after the first half of measuring the archive.
  ///
  /// In zh, this message translates to:
  /// **'可以接着测了，约 1 分钟。请不要离开这个 App。'**
  String get measureReady;

  /// Button that starts the second half of measuring the archive.
  ///
  /// In zh, this message translates to:
  /// **'接着测'**
  String get measureContinue;

  /// Button that deletes the filled archive.
  ///
  /// In zh, this message translates to:
  /// **'不测了，删掉这些消息'**
  String get measureDiscard;

  /// Advice before measuring the archive.
  ///
  /// In zh, this message translates to:
  /// **'请先接上充电器，测的时候不要离开这个 App。'**
  String get measurePlug;

  /// A short time.
  ///
  /// In zh, this message translates to:
  /// **'{ms} 毫秒'**
  String measureMilliseconds(String ms);

  /// A longer time.
  ///
  /// In zh, this message translates to:
  /// **'{s} 秒'**
  String measureSeconds(String s);

  /// How often a step ran, and how long it took nine times out of ten. The time comes from measureMilliseconds or measureSeconds.
  ///
  /// In zh, this message translates to:
  /// **'{count} 次，九成在 {time}以内'**
  String measureSpread(int count, String time);

  /// How often a step failed, and why.
  ///
  /// In zh, this message translates to:
  /// **'{count} 次失败：{reasons}'**
  String measureFailed(int count, String reasons);

  /// Instead of a time when a step failed every time.
  ///
  /// In zh, this message translates to:
  /// **'没有成功过'**
  String get measureNever;

  /// A step was as fast as required.
  ///
  /// In zh, this message translates to:
  /// **'达标，要求 {limit}以内'**
  String measureLimitMet(String limit);

  /// A step was slower than required.
  ///
  /// In zh, this message translates to:
  /// **'没有达标，要求 {limit}以内'**
  String measureLimitMissed(String limit);

  /// A step that runs once for each kind of address.
  ///
  /// In zh, this message translates to:
  /// **'{step}，{family}'**
  String measureFamilyStep(String step, String family);

  /// One of several reasons why a step failed, and how often.
  ///
  /// In zh, this message translates to:
  /// **'{reason} {count} 次'**
  String measureReasonTimes(String reason, int count);

  /// Between several reasons.
  ///
  /// In zh, this message translates to:
  /// **'，'**
  String get measureReasonComma;

  /// Name of the step `dns` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'查询域名'**
  String get measureStepDns;

  /// Name of the step `tcp` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'建立连接'**
  String get measureStepTcp;

  /// Name of the step `tls` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'加密握手'**
  String get measureStepTls;

  /// Name of the step `versions` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'读取版本'**
  String get measureStepVersions;

  /// Name of the step `server_info` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'读取服务器信息'**
  String get measureStepServerInfo;

  /// Name of the step `stun_udp` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'中继，UDP'**
  String get measureStepStunUdp;

  /// Name of the step `stun_tcp` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'中继，TCP'**
  String get measureStepStunTcp;

  /// Name of the step `stun_tcp_443` (core/usir-measure): the relay on the port of web pages.
  ///
  /// In zh, this message translates to:
  /// **'中继，TCP 的 443 端口'**
  String get measureStepStunTcp443;

  /// Name of the step `app_start` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'启动 App'**
  String get measureStepAppStart;

  /// Name of the step `archive_fill` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'写入全部消息'**
  String get measureStepArchiveFill;

  /// Name of the step `archive_fill_slowest` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'最慢的一次写入，200 条'**
  String get measureStepArchiveFillSlowest;

  /// Name of the step `archive_receive` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'收到一条消息'**
  String get measureStepArchiveReceive;

  /// Name of the step `archive_open` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'打开聊天记录'**
  String get measureStepArchiveOpen;

  /// Name of the step `archive_list` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'从打开到看见会话列表'**
  String get measureStepArchiveList;

  /// Name of the step `archive_other_previews` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'读出其余会话的最新一条'**
  String get measureStepArchiveOtherPreviews;

  /// Name of the step `archive_first_chat` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'第一次打开会话'**
  String get measureStepArchiveFirstChat;

  /// Name of the step `archive_first_page` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'第一次向上翻一页'**
  String get measureStepArchiveFirstPage;

  /// Name of the step `archive_chat` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'打开一个会话'**
  String get measureStepArchiveChat;

  /// Name of the step `archive_page` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'向上翻一页'**
  String get measureStepArchivePage;

  /// Name of the step `archive_jump` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'跳到一条旧消息'**
  String get measureStepArchiveJump;

  /// Name of the step `archive_export` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'全部读出，用于备份'**
  String get measureStepArchiveExport;

  /// Name of the step `archive_delete_chat` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'删掉最大的会话'**
  String get measureStepArchiveDeleteChat;

  /// Why a step failed: `dns` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'查不到域名'**
  String get measureErrorDns;

  /// Why a step failed: `timeout` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'超时'**
  String get measureErrorTimeout;

  /// Why a step failed: `refused` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'被拒绝'**
  String get measureErrorRefused;

  /// Why a step failed: `reset` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'被中断'**
  String get measureErrorReset;

  /// Why a step failed: `closed` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'被关闭'**
  String get measureErrorClosed;

  /// Why a step failed: `tls` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'加密握手失败'**
  String get measureErrorTls;

  /// Why a step failed: `certificate` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'证书不对'**
  String get measureErrorCertificate;

  /// Why a step failed: `unreachable` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'网络不通'**
  String get measureErrorUnreachable;

  /// Why a step failed: `answer` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'答复的不是服务器'**
  String get measureErrorAnswer;

  /// Why a step failed: the server answered with this HTTP status.
  ///
  /// In zh, this message translates to:
  /// **'服务器答 {status}'**
  String measureErrorHttp(String status);

  /// Why a step failed, with the word or code that the result holds.
  ///
  /// In zh, this message translates to:
  /// **'其他：{code}'**
  String measureErrorOther(String code);

  /// Error: only one measurement runs at a time.
  ///
  /// In zh, this message translates to:
  /// **'另一项测量还没有结束，请等一会儿。'**
  String get measureBusy;

  /// Error: the address of the server is not one.
  ///
  /// In zh, this message translates to:
  /// **'地址不对。要以 https:// 开头，后面是服务器的名称。'**
  String get measureServerInvalid;
}

class _MeasureLocalizationsDelegate
    extends LocalizationsDelegate<MeasureLocalizations> {
  const _MeasureLocalizationsDelegate();

  @override
  Future<MeasureLocalizations> load(Locale locale) {
    return SynchronousFuture<MeasureLocalizations>(
      lookupMeasureLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_MeasureLocalizationsDelegate old) => false;
}

MeasureLocalizations lookupMeasureLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return MeasureLocalizationsEn();
    case 'zh':
      return MeasureLocalizationsZh();
  }

  throw FlutterError(
    'MeasureLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
