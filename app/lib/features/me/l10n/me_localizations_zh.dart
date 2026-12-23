// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'me_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class MeLocalizationsZh extends MeLocalizations {
  MeLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get meTab => '我的';

  @override
  String get meTitle => '我的';

  @override
  String get meSessionLoading => '正在读取账号状态';

  @override
  String get meSignedOut => '未登录';

  @override
  String meSignedIn(String userId) {
    return '已登录：$userId';
  }

  @override
  String get meTakeoverPending => '正在接管，等待旧设备确认';

  @override
  String get meReadOnly => '只读：这台设备不能再发送';

  @override
  String get meArchiveUnavailable => '这台手机上的聊天记录打不开';

  @override
  String meCoreVersion(String version) {
    return '核心库 $version';
  }
}
