// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'messages_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class MessagesLocalizationsZh extends MessagesLocalizations {
  MessagesLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get messagesTab => '消息';

  @override
  String get messagesTitle => '消息';

  @override
  String get messagesEmpty => '还没有私聊';
}
