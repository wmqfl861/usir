// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'scan_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class ScanLocalizationsZh extends ScanLocalizations {
  ScanLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get scanTitle => '扫一扫';

  @override
  String get scanHint => '扫别人或者社群的二维码，也可以粘贴他们的链接。';

  @override
  String get scanPicture => '相机的画面，正在找二维码';

  @override
  String get scanNotAllowedTitle => 'U社 还不能使用相机';

  @override
  String get scanNotAllowedText => '扫二维码要用相机，请在手机的设置里允许。画面只用来找二维码，不保存，也不发给任何人。';

  @override
  String get scanOpenSettings => '打开手机的设置';

  @override
  String get scanNoSettings => '打不开手机的设置，请自己到设置里找到 U社。';

  @override
  String get scanBusyTitle => '相机打不开';

  @override
  String get scanBusyText => '可能有别的 App 正在用它。关掉那个 App，再试一次。';

  @override
  String get scanMissingTitle => '这部手机没有能用的相机';

  @override
  String get scanMissingText => '请对方把链接发给你，点开或者粘贴都可以。';

  @override
  String get scanPaste => '粘贴链接';

  @override
  String get scanNothingToPaste => '剪贴板里没有文字';

  @override
  String scanUnknownTitle(String from) {
    String _temp0 = intl.Intl.selectLogic(from, {
      'code': '这不是 U社 的二维码',
      'other': '这不是 U社 的链接',
    });
    return '$_temp0';
  }

  @override
  String get scanUnknownText => '这里能打开的是别人和社群的二维码和链接，还有网页地址。';

  @override
  String scanMalformedTitle(String from) {
    String _temp0 = intl.Intl.selectLogic(from, {
      'code': '这个二维码不完整',
      'other': '这个链接不完整',
    });
    return '$_temp0';
  }

  @override
  String get scanMalformedText => '请对方在 U社 里重新打开二维码，或者重新复制一次链接。';

  @override
  String get scanMigrationTitle => '这是换手机用的二维码';

  @override
  String get scanMigrationText => '请在旧手机的迁移页面里扫码。';

  @override
  String get scanWebTitle => '要打开这个网页吗？';

  @override
  String get scanWebText => '先看清楚是不是你要去的网站。';

  @override
  String get scanWebOpen => '打开网页';

  @override
  String get scanCommunityTitle => '这是一个社群';
}
