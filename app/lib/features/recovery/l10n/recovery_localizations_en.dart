// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'recovery_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class RecoveryLocalizationsEn extends RecoveryLocalizations {
  RecoveryLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get recoveryHeading => 'Keep a recovery key';

  @override
  String get recoveryIntro =>
      'Your messages are encrypted, and only this phone can open them. After you change phones or lose this one, the recovery key lets you carry on with the new one and get back the messages that are still on the server.';

  @override
  String get recoveryWarningTitle => 'There is no other way';

  @override
  String get recoveryWarning =>
      'If you lose this phone and have neither a recovery key nor a backup file, your messages are lost. The server can’t open them, and the people who make this app can’t bring them back either.';

  @override
  String get recoveryMakeKey => 'Make a recovery key';

  @override
  String get recoveryOwnPassword => 'Use a password of my own';

  @override
  String get recoveryLater => 'Later';

  @override
  String get recoveryLaterTitle => 'Go on without one?';

  @override
  String get recoveryLaterText =>
      'You can add one later under “Me”. If you lose the phone before that, your messages are lost.';

  @override
  String get recoveryKeyHeading => 'Your recovery key';

  @override
  String get recoveryKeyIntro =>
      'Write it down or save it in a password manager, somewhere you can reach without this phone. Give it to nobody: whoever has it and gets into your account can read your messages.';

  @override
  String get recoveryKeyOnce =>
      'Once you leave this page, you can’t see it again. If it gets lost while you still have this phone, you can make a new one under “Me”.';

  @override
  String get recoveryPasswordHeading => 'Choose a recovery password';

  @override
  String get recoveryPasswordIntro =>
      'You’ll need it when you change phones, so make it one you can remember. If you forget it, nobody can help you. A few unrelated words in a row work well.';

  @override
  String get recoveryNotReady =>
      'The encryption of this account is still being set up, which needs the server. You can finish this step once that is done.';

  @override
  String get recoveryKeySet => 'Recovery key set';

  @override
  String get recoveryPasswordSet => 'Recovery password set';

  @override
  String get recoveryHaveKey => 'Your recovery key is set';

  @override
  String get recoveryHavePassword => 'Your recovery password is set';

  @override
  String get recoveryHaveIntro =>
      'After you change phones or lose this one, enter it on the new phone to carry on with this account and to get back the messages that are still on the server.';

  @override
  String get recoveryReplace =>
      'Can’t find it, or may somebody else have seen it? Set a new one. You don’t need the old one for that, and it opens nothing afterwards.';

  @override
  String get recoveryAnotherKey => 'Make another recovery key';

  @override
  String get recoveryAnotherPassword => 'Choose another recovery password';

  @override
  String get recoveryToKey => 'Use a recovery key instead';
}
