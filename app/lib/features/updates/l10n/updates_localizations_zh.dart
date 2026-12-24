// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'updates_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class UpdatesLocalizationsZh extends UpdatesLocalizations {
  UpdatesLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get updatesTitle => '检查更新';

  @override
  String get updatesLooking => '正在看官网上有没有新版本';

  @override
  String get updatesNone => '已经是最新的版本';

  @override
  String get updatesNoneText => 'App 每天自己看一次，有新版本时告诉你。';

  @override
  String get updatesLookAgain => '再看一次';

  @override
  String get updatesNew => '有新版本';

  @override
  String get updatesHow =>
      '更新以后，聊天记录和设置都还在。下载好了，手机会问你要不要更新；第一次还会先问，是否允许 U社 安装应用。';

  @override
  String get updatesNotes => '有什么变化';

  @override
  String updatesFacts(String version, String date, String size) {
    return '版本 $version，$date发布，$size';
  }

  @override
  String get updatesInstall => '下载并安装';

  @override
  String get updatesInstallNow => '安装';

  @override
  String get updatesDownloading => '正在下载';

  @override
  String updatesProgress(String done, String total) {
    return '$done，共 $total';
  }

  @override
  String get updatesStay => '可以先去别的页面，但是不要关掉 App。下载好了，手机会问你要不要更新。';

  @override
  String get updatesStop => '停下';

  @override
  String get updatesReady => '下载好了，还没有安装';

  @override
  String get updatesReadyText => '点“安装”，手机会问你要不要更新。没有反应的话，到官网下载安装包，自己装。';

  @override
  String get updatesWebsite => '打开官网的下载页';

  @override
  String get updatesTooOld => '先更新，再接着用';

  @override
  String get updatesTooOldText => '手机上的这个版本太旧了：可能收发不了消息，也可能有已经修好的安全问题。';

  @override
  String get updatesLater => '以后再说';

  @override
  String get updatesNotHere => '新版本在这台手机上装不了';

  @override
  String updatesNotHereText(String version, String android) {
    return '新版本 $version 要安卓 $android 或更新的系统。现在这个版本可以接着用。';
  }

  @override
  String updatesStuckText(String version, String android, String page) {
    return '新版本 $version 要安卓 $android 或更新的系统，手机上的这个版本又太旧了：可能收发不了消息，也可能有已经修好的安全问题。最好换一台手机用。换之前先在“我的”里打开“$page”，把聊天记录带过去。';
  }

  @override
  String get updatesGoOn => '知道了';

  @override
  String get updatesListRefused => '官网给的版本信息不对，App 没有采用。过一阵再试。';

  @override
  String get updatesPackageRefused =>
      '下载到的安装包不是 U社 发布的那一个，已经删掉，什么也没有装。过一阵再试，不要装别处来的安装包。';

  @override
  String updatesStrip(String version) {
    return '有新版本 $version，可以更新了';
  }

  @override
  String get updatesStripTooOld => '这个版本太旧了，可能收发不了消息';

  @override
  String get updatesNewShort => '有新版本';
}
