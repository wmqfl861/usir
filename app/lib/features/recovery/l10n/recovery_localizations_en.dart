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
      'Your messages are encrypted, and only this phone can open them. After you change phones or lose this one, the recovery key lets you carry on with the new one and get back the messages that are still on the server, without confirming each of your contacts again.';

  @override
  String get recoveryWarningTitle => 'There is no other way';

  @override
  String get recoveryWarning =>
      'If you lose this phone and have neither a recovery key nor a backup file, your messages are lost. The server cannot open them, and the people who make this app cannot bring them back either.';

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
      'Once you leave this page, you cannot see it again. If it gets lost while you still have this phone, you can make a new one under “Me”.';

  @override
  String get recoveryPasswordHeading => 'Choose a recovery password';

  @override
  String get recoveryPasswordIntro =>
      'You need it when you change phones, so choose one that you can remember. If you forget it, nobody can help you. A few unrelated words in a row work well.';

  @override
  String get recoveryNotReady =>
      'The encryption of this account is still being set up, which needs the server. You can finish this step once that is done.';

  @override
  String get recoveryKeySet => 'Recovery key set';

  @override
  String get recoveryPasswordSet => 'Recovery password set';

  @override
  String get recoveryHaveKey => 'Recovery key is set';

  @override
  String get recoveryHavePassword => 'Recovery password is set';

  @override
  String get recoveryHaveIntro =>
      'After you change phones or lose this one, enter it on the new phone to carry on with this account and to get back the messages that are still on the server.';

  @override
  String get recoveryReplace =>
      'If you cannot find it, or somebody else may have seen it, set a new one. You do not need the old one for that, and it opens nothing afterwards.';

  @override
  String get recoveryAnotherKey => 'Make another recovery key';

  @override
  String get recoveryAnotherPassword => 'Choose another recovery password';

  @override
  String get recoveryToKey => 'Use a recovery key instead';

  @override
  String get recoveryReset => 'Set up encryption anew';

  @override
  String get recoveryResetText =>
      'All encryption keys of the account are replaced by new ones. Do this only if you cannot bring over the present ones, or if somebody else may have them. There is no way back.';

  @override
  String get recoveryResetAfter => 'Once it is done';

  @override
  String get recoveryResetMessages =>
      'Old messages on the server cannot be opened';

  @override
  String get recoveryResetMessagesMay =>
      'Old messages on the server may stay locked';

  @override
  String get recoveryResetMessagesStay => 'Earlier messages can still be read';

  @override
  String get recoveryResetMessagesText =>
      'What is on this phone already can still be read.';

  @override
  String get recoveryResetContacts => 'Contacts have to confirm you again';

  @override
  String get recoveryResetContactsText =>
      'The app tells them. Whoever has checked your code in person has to do that again.';

  @override
  String get recoveryResetSecret => 'The old recovery key stops working';

  @override
  String get recoveryResetSecretText =>
      'A recovery password, too. First set up a new one, on the next page.';

  @override
  String get recoveryResetKeyTitle => 'Could somebody else have your key?';

  @override
  String get recoveryResetKeyText =>
      'Then replace the key instead. This does not keep them out: your key opens the new encryption just as well.';

  @override
  String get recoveryResetGo => 'Set up anew';

  @override
  String get recoveryResetSure => 'Set up encryption anew?';

  @override
  String get recoveryResetSureText =>
      'Contacts have to confirm you again. There is no way back.';

  @override
  String get recoveryResetVerify =>
      'Once that is confirmed, the encryption keys are replaced at once. There is no way back.';

  @override
  String get recoveryResetDone => 'Encryption is set up anew';

  @override
  String get recoveryResetDoneText =>
      'Keep the new recovery key or password safe: from now on, it is what brings your messages back. You can throw away the old one.';

  @override
  String get recoveryResetDoneKeyText =>
      'The 12 words and key files are the same as before and still work.';

  @override
  String get recoveryResetTell => 'Tell the contacts that matter';

  @override
  String get recoveryResetTellText =>
      'They see that your identity has changed and cannot tell whether it was you or somebody posing as you. Tell them in person, and scan each other’s codes while you are at it.';

  @override
  String get recoveryResetRowText =>
      'If somebody else may have the encryption keys';

  @override
  String get recoveryResetReplaced =>
      'This account has replaced its key before, so encryption cannot be set up anew by itself. Replace the key once more: that brings new encryption keys with it.';
}
