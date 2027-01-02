// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'directory_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class DirectoryLocalizationsZh extends DirectoryLocalizations {
  DirectoryLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get directoryTitle => '公开的社群';

  @override
  String get directoryEntry => '搜索公开的社群，或者粘贴链接';

  @override
  String get directoryField => '关键词，或者社群的链接';

  @override
  String get directoryClear => '清空';

  @override
  String directorySearchFor(String text) {
    return '搜索“$text”';
  }

  @override
  String get directoryTooLong => '太长了，最多 100 个字。';

  @override
  String get directoryOpenLink => '打开这个链接';

  @override
  String get directoryLinkStays => '链接不会发给社群目录。';

  @override
  String get directoryAll => '全部';

  @override
  String directoryTag(String tag) {
    return '标签：$tag';
  }

  @override
  String get directoryTagOff => '不再按这个标签找';

  @override
  String get directoryJoined => '已加入';

  @override
  String get directoryNone => '没有找到';

  @override
  String get directoryNoneText => '换个词或者换个兴趣试试。没有公开的社群搜不到，要用它的链接或者二维码打开。';

  @override
  String get directoryNotFinished => '还没有找完';

  @override
  String get directoryGoOn => '继续找';

  @override
  String get directoryUnavailable =>
      '现在用不了社群目录。可能是暂时连不上，也可能是你的服务器没有连接目录。有社群的链接，可以粘贴到上面打开。';

  @override
  String get directoryTags => '标签';
}
