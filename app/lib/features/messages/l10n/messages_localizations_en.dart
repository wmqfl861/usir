// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'messages_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class MessagesLocalizationsEn extends MessagesLocalizations {
  MessagesLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get messagesTab => 'Messages';

  @override
  String get messagesTitle => 'Messages';

  @override
  String get messagesEmpty => 'No private chats yet';
}
