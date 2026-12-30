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

  /// A measurement: whether notices of new messages come while the app is closed. Also the title of its page.
  ///
  /// In zh, this message translates to:
  /// **'消息提醒'**
  String get measureNotices;

  /// What the measurement of the notices is for.
  ///
  /// In zh, this message translates to:
  /// **'App 没打开的时候，新消息的提醒来不来、晚多久。要一天，照常用手机就行'**
  String get measureNoticesAbout;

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

  /// Name of the row that says where the phone keeps the key that the app's data on it is encrypted with.
  ///
  /// In zh, this message translates to:
  /// **'密钥放在'**
  String get measureKey;

  /// In the row about the key: a chip of the phone made for that keeps it.
  ///
  /// In zh, this message translates to:
  /// **'安全硬件里'**
  String get measureKeyInHardware;

  /// In the row about the key: this phone has no such chip, and the system keeps it.
  ///
  /// In zh, this message translates to:
  /// **'系统的软件里'**
  String get measureKeyInSoftware;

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

  /// How the notices are measured.
  ///
  /// In zh, this message translates to:
  /// **'App 会在测试服务器上建两个只用一次的账号，请服务器在一天里不定时地发些消息来。你关掉 App，照常用手机，第二天再回来看来了几条、晚了多久。'**
  String get measureNoticesHow;

  /// Label of the field for the name of the server that sends the messages.
  ///
  /// In zh, this message translates to:
  /// **'服务器名称'**
  String get measureServerName;

  /// What to type into the field for the name of the server.
  ///
  /// In zh, this message translates to:
  /// **'测试服务器的名称，例如 chat.example.org'**
  String get measureServerNameHelper;

  /// Label of the field for the invite code of the server that sends the messages.
  ///
  /// In zh, this message translates to:
  /// **'邀请码'**
  String get measureInviteCode;

  /// What to type into the field for the invite code.
  ///
  /// In zh, this message translates to:
  /// **'我们没有给你的话，就空着'**
  String get measureInviteCodeHelper;

  /// Button that makes the account for the measurement of the notices.
  ///
  /// In zh, this message translates to:
  /// **'准备'**
  String get measurePrepare;

  /// Heading above the ways for the phone to hear of new messages.
  ///
  /// In zh, this message translates to:
  /// **'怎样知道有新消息'**
  String get measureNoticesWay;

  /// A way for the phone to hear of new messages: Apple's push service. Also the name of its results.
  ///
  /// In zh, this message translates to:
  /// **'苹果推送'**
  String get measureWayApple;

  /// A way for the phone to hear of new messages: Google's push service. Also the name of its results.
  ///
  /// In zh, this message translates to:
  /// **'谷歌推送'**
  String get measureWayGoogle;

  /// What Google's push service needs.
  ///
  /// In zh, this message translates to:
  /// **'手机上要有谷歌服务'**
  String get measureWayGoogleAbout;

  /// A way for the phone to hear of new messages: the service UnifiedPush. Also the name of its results.
  ///
  /// In zh, this message translates to:
  /// **'UnifiedPush'**
  String get measureWayUnifiedPush;

  /// What UnifiedPush needs.
  ///
  /// In zh, this message translates to:
  /// **'手机上要装有支持它的 App，例如 ntfy'**
  String get measureWayUnifiedPushAbout;

  /// A way for the phone to hear of new messages: the app keeps a connection to the server. Also the name of its results.
  ///
  /// In zh, this message translates to:
  /// **'App 自己保持连接'**
  String get measureWayOwnConnection;

  /// What it means that the app keeps a connection.
  ///
  /// In zh, this message translates to:
  /// **'不用装别的，多费一点电'**
  String get measureWayOwnConnectionAbout;

  /// Name of the progress bar while the push service gives the phone an address.
  ///
  /// In zh, this message translates to:
  /// **'正在登记，几秒钟就好'**
  String get measureNoticesRegistering;

  /// Shown when the user has not allowed the app to show notices.
  ///
  /// In zh, this message translates to:
  /// **'没有允许这个 App 发通知，所以收不到提醒。请在手机的设置里允许，再回到这里。'**
  String get measureNoticesNotAllowed;

  /// Shown when the phone has no push service, or it does not answer. The name in quotes is that of measureWayOwnConnection.
  ///
  /// In zh, this message translates to:
  /// **'这种方式在这台手机上用不了。请选另一种，“App 自己保持连接”每台手机都行。'**
  String get measureNoticesNoService;

  /// Shown when the gateway does not send to the push service of the user's UnifiedPush distributor. The name in quotes is that of measureWayOwnConnection.
  ///
  /// In zh, this message translates to:
  /// **'你的 UnifiedPush 用的推送服务，不在我们支持的名单里。请给它换一个服务，或者选“App 自己保持连接”。'**
  String get measureNoticesNotSupported;

  /// Shown when the phone does not let the app work while it sleeps. The word in quotes is that of measureNoticesAllow.
  ///
  /// In zh, this message translates to:
  /// **'手机睡着以后，可能不让这个 App 联网，提醒会晚到。点“允许”可以放开它；想知道不放开是什么样，就不点，直接测。'**
  String get measureNoticesHeldBack;

  /// Button that has the phone ask whether the app may work while the phone sleeps.
  ///
  /// In zh, this message translates to:
  /// **'允许'**
  String get measureNoticesAllow;

  /// Heading above the choices for how long the notices are measured.
  ///
  /// In zh, this message translates to:
  /// **'测多久'**
  String get measureNoticesTime;

  /// A choice for how long the notices are measured.
  ///
  /// In zh, this message translates to:
  /// **'一天'**
  String get measureNoticesDay;

  /// A choice for how long the notices are measured.
  ///
  /// In zh, this message translates to:
  /// **'一小时，先试试'**
  String get measureNoticesHour;

  /// How many messages come while the notices are measured.
  ///
  /// In zh, this message translates to:
  /// **'{count} 条消息'**
  String measureNoticesMessages(int count);

  /// Label of the field in which testers describe how the phone is set up.
  ///
  /// In zh, this message translates to:
  /// **'手机的设置'**
  String get measurePhoneSettings;

  /// What to type into the field for the settings of the phone.
  ///
  /// In zh, this message translates to:
  /// **'和省电、自启动有关的，例如 自启动关-省电默认。改了设置就改一下'**
  String get measurePhoneSettingsHelper;

  /// Button under the field for the settings of the phone: opens the page that the maker of the phone has for them.
  ///
  /// In zh, this message translates to:
  /// **'去手机的设置里改'**
  String get measurePhoneSettingsOpen;

  /// Shown while the messages come.
  ///
  /// In zh, this message translates to:
  /// **'第一条消息一分钟后就来，先等它一下。然后关掉 App，照常用手机。到 {time} 就测完了，那以后再回到这一页。'**
  String measureNoticesOn(String time);

  /// Shown when all messages have come, or can come no more.
  ///
  /// In zh, this message translates to:
  /// **'测完了，请保存结果。'**
  String get measureNoticesOver;

  /// Button that asks the server which messages there were, and shows how they came.
  ///
  /// In zh, this message translates to:
  /// **'看现在的结果'**
  String get measureNoticesLook;

  /// Button that ends the measurement of the notices and keeps its results.
  ///
  /// In zh, this message translates to:
  /// **'结束并保存'**
  String get measureNoticesEnd;

  /// Question before the measurement of the notices ends while messages still come.
  ///
  /// In zh, this message translates to:
  /// **'现在就结束？'**
  String get measureNoticesEndAsk;

  /// What it means to end the measurement of the notices early.
  ///
  /// In zh, this message translates to:
  /// **'后面的消息就不算了。到现在的结果会存好。'**
  String get measureNoticesEndText;

  /// Button that ends the measurement of the notices without results.
  ///
  /// In zh, this message translates to:
  /// **'不测了'**
  String get measureNoticesDiscard;

  /// Question before the measurement of the notices ends without results.
  ///
  /// In zh, this message translates to:
  /// **'不要这次的结果？'**
  String get measureNoticesDiscardAsk;

  /// What it means to end the measurement of the notices without results.
  ///
  /// In zh, this message translates to:
  /// **'到现在的结果会删掉，不能恢复。'**
  String get measureNoticesDiscardText;

  /// Title of the page, and name of the row that leads there: what the home screen shows on the app's icon.
  ///
  /// In zh, this message translates to:
  /// **'图标上的数字'**
  String get measureIcon;

  /// Below the row about the number on the icon, while the tester has not looked yet.
  ///
  /// In zh, this message translates to:
  /// **'收到通知时，桌面的图标上有没有数字。去看一眼，不到一分钟'**
  String get measureIconAbout;

  /// At the top of the page about the number on the icon: what to do.
  ///
  /// In zh, this message translates to:
  /// **'点下面的按钮，App 出一条通知，请桌面在图标上写 {count}。然后回到桌面看一眼 App 的图标，再回来选看到的是什么。'**
  String measureIconHow(int count);

  /// Button that shows a notification, so that there is something to see on the icon.
  ///
  /// In zh, this message translates to:
  /// **'出一条通知'**
  String get measureIconShow;

  /// Heading above the choices of what the tester has seen on the icon.
  ///
  /// In zh, this message translates to:
  /// **'图标上有什么'**
  String get measureIconSeen;

  /// Choice: the icon has the number that the app has asked for.
  ///
  /// In zh, this message translates to:
  /// **'数字 {count}'**
  String measureIconNumber(int count);

  /// Choice: the icon has a number, but not the one that the app has asked for.
  ///
  /// In zh, this message translates to:
  /// **'别的数字'**
  String get measureIconOther;

  /// Choice: the icon has a dot without a number.
  ///
  /// In zh, this message translates to:
  /// **'只有一个圆点'**
  String get measureIconDot;

  /// Choice: the icon looks as always.
  ///
  /// In zh, this message translates to:
  /// **'什么也没有'**
  String get measureIconNothing;

  /// A length of time in minutes, in the results.
  ///
  /// In zh, this message translates to:
  /// **'{min} 分钟'**
  String measureMinutes(String min);

  /// Why a step failed: `missing` (core/usir-measure). The phone has not heard of the message.
  ///
  /// In zh, this message translates to:
  /// **'没有收到'**
  String get measureErrorMissing;

  /// Error: `USIR_DIAGNOSTICS_ACCOUNT_IN_USE`.
  ///
  /// In zh, this message translates to:
  /// **'这个 App 里已经有一个账号，不是测试用的，所以没有动它。请换一台手机测这一项。'**
  String get measureAccountInUse;

  /// Error: `USIR_DIAGNOSTICS_NOTHING_LATER`.
  ///
  /// In zh, this message translates to:
  /// **'这台服务器不能定时发消息，这一项测不了。请填我们给你的测试服务器。'**
  String get measureNothingLater;

  /// A measurement: whether two phones connect without a server in between. Also the title of its page.
  ///
  /// In zh, this message translates to:
  /// **'两台手机直连'**
  String get measureDirect;

  /// What the measurement of direct connections is for.
  ///
  /// In zh, this message translates to:
  /// **'两台手机能不能直接连上、要多久。要两个人一起，约 2 分钟'**
  String get measureDirectAbout;

  /// Explains the measurement of direct connections, at the top of its page.
  ///
  /// In zh, this message translates to:
  /// **'要两个人、两台手机，各用各的网络：一台等着，另一台去连 20 次，约 2 分钟。连上以后，两台手机彼此看得到对方的 IP 地址。结果里没有它，只有你们各自写的网络。'**
  String get measureDirectHow;

  /// Why a test account is made before the measurement of direct connections.
  ///
  /// In zh, this message translates to:
  /// **'先在测试服务器上建一个只用一次的账号，两台手机都要建。'**
  String get measureDirectPrepare;

  /// Heading above the choice between mainland China and elsewhere.
  ///
  /// In zh, this message translates to:
  /// **'这台手机在哪里'**
  String get measurePlace;

  /// Choice: the phone is in mainland China.
  ///
  /// In zh, this message translates to:
  /// **'中国大陆'**
  String get measureInMainland;

  /// Choice: the phone is not in mainland China.
  ///
  /// In zh, this message translates to:
  /// **'其他地方'**
  String get measureElsewhere;

  /// Heading above the choice of what a phone does in the measurement of direct connections.
  ///
  /// In zh, this message translates to:
  /// **'这台手机做什么'**
  String get measureRole;

  /// Choice: the phone waits for connections.
  ///
  /// In zh, this message translates to:
  /// **'等着对方来连'**
  String get measureRoleWait;

  /// Choice: the phone makes the connections and measures them.
  ///
  /// In zh, this message translates to:
  /// **'去连对方，记下结果'**
  String get measureRoleConnect;

  /// Name of the ID that the other tester has to type in; a tap copies it.
  ///
  /// In zh, this message translates to:
  /// **'这台手机的测试账号'**
  String get measureTestAccount;

  /// What the tester does with the ID of the test account.
  ///
  /// In zh, this message translates to:
  /// **'发给对方，请对方填上。不要发给别人：知道它的人也能来连，看得到这台手机的 IP 地址。'**
  String get measureTestAccountAbout;

  /// Button: from now on the other phone can connect to this one.
  ///
  /// In zh, this message translates to:
  /// **'开始等'**
  String get measureWait;

  /// Name of the progress bar while the phone waits for connections.
  ///
  /// In zh, this message translates to:
  /// **'正在等对方来连，请不要离开这个 App'**
  String get measureWaiting;

  /// How often another phone has connected to this one while it waits.
  ///
  /// In zh, this message translates to:
  /// **'{count, plural, =0{还没有连上过} other{连上过 {count} 次}}'**
  String measureWaitingCount(int count);

  /// Name of the field for the ID that the other phone shows.
  ///
  /// In zh, this message translates to:
  /// **'对方的测试账号'**
  String get measureOtherAccount;

  /// Where to find the ID of the other phone.
  ///
  /// In zh, this message translates to:
  /// **'写在对方手机的这一页上，以 @ 开头'**
  String get measureOtherAccountHelper;

  /// Error: what the tester typed in is not the ID of an account.
  ///
  /// In zh, this message translates to:
  /// **'这不是测试账号。请让对方点一下账号，复制以后发给你。'**
  String get measureOtherAccountWrong;

  /// Error: `USIR_DIAGNOSTICS_NOBODY_THERE`.
  ///
  /// In zh, this message translates to:
  /// **'对方的手机没有回答。请对方点“开始等”，留在这一页上；再核对一下账号。'**
  String get measureNobodyThere;

  /// What it means to leave the page while the phone waits for connections.
  ///
  /// In zh, this message translates to:
  /// **'对方就连不上这台手机了。'**
  String get measureLeaveWaiting;

  /// Button: logs out of the account that was made for the tests.
  ///
  /// In zh, this message translates to:
  /// **'测完了，退出测试账号'**
  String get measureEndAccount;

  /// How many connections went straight from phone to phone.
  ///
  /// In zh, this message translates to:
  /// **'直接连上'**
  String get measureSumDirect;

  /// How many connections went through a relay.
  ///
  /// In zh, this message translates to:
  /// **'经中继连上'**
  String get measureSumRelayed;

  /// How many connections failed.
  ///
  /// In zh, this message translates to:
  /// **'没有连上'**
  String get measureSumFailed;

  /// How many connections came up fast enough.
  ///
  /// In zh, this message translates to:
  /// **'{limit}内连上'**
  String measureSumInTime(String limit);

  /// How many of all connections.
  ///
  /// In zh, this message translates to:
  /// **'{part} / {total} 次'**
  String measureSumOf(int part, int total);

  /// Step `p2p_answer` (core/usir-measure): from the offer until the answer, by way of the servers.
  ///
  /// In zh, this message translates to:
  /// **'等到对方应答'**
  String get measureStepP2pAnswer;

  /// Step `p2p_candidates` (core/usir-measure): until the phone knows all addresses that it can be reached at.
  ///
  /// In zh, this message translates to:
  /// **'找齐自己的网络地址'**
  String get measureStepP2pCandidates;

  /// Step `p2p_handshake` (core/usir-measure).
  ///
  /// In zh, this message translates to:
  /// **'从应答到连通'**
  String get measureStepP2pHandshake;

  /// Step `p2p_direct` (core/usir-measure): all of it, for a connection from phone to phone.
  ///
  /// In zh, this message translates to:
  /// **'直接连上，全程'**
  String get measureStepP2pDirect;

  /// Step `p2p_relayed` (core/usir-measure): all of it, for a connection through a relay.
  ///
  /// In zh, this message translates to:
  /// **'经中继连上，全程'**
  String get measureStepP2pRelayed;

  /// Step `p2p_direct_rtt` (core/usir-measure): a small message there and back.
  ///
  /// In zh, this message translates to:
  /// **'直连时一来一回'**
  String get measureStepP2pDirectRtt;

  /// Step `p2p_relayed_rtt` (core/usir-measure): a small message there and back.
  ///
  /// In zh, this message translates to:
  /// **'经中继时一来一回'**
  String get measureStepP2pRelayedRtt;

  /// Why a connection failed: `USIR_P2P_CONNECT_FAILED`.
  ///
  /// In zh, this message translates to:
  /// **'两台手机之间没有通的路'**
  String get measureErrorNoPath;

  /// Why a connection failed: `USIR_P2P_PEER_LEFT`.
  ///
  /// In zh, this message translates to:
  /// **'对方中断了'**
  String get measureErrorPeerLeft;

  /// Why a connection failed: `USIR_P2P_UNREACHABLE`.
  ///
  /// In zh, this message translates to:
  /// **'请求送不到对方'**
  String get measureErrorPeerUnreachable;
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
