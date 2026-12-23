// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'backup_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class BackupLocalizationsEn extends BackupLocalizations {
  BackupLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get backupPickFile => 'Choose a file';

  @override
  String get backupPickAnother => 'Tap to choose another file';

  @override
  String get backupPassword => 'The file’s password';

  @override
  String get backupNewPassword => 'Password';

  @override
  String get backupNewPasswordHint => 'At least 12 characters';

  @override
  String get backupNewPasswordFine => 'This password will do';

  @override
  String get backupNewPasswordSimple =>
      'Too easy to guess: use more than digits, and more than two different characters';

  @override
  String get backupNewPasswordAgain => 'Type it again';

  @override
  String get backupNewPasswordDiffers => 'Not the same as above';

  @override
  String get backupGenerate => 'Make one up for me';

  @override
  String get backupGeneratedTitle => 'Your password';

  @override
  String get backupGeneratedHint =>
      'Write it down, or save it in a password manager. Once you leave this page, you can’t see it again.';

  @override
  String get backupGenerateAnother => 'Another one';

  @override
  String get backupOwnPassword => 'Choose my own';

  @override
  String backupTypeBack(int count) {
    return 'Type its last $count characters to show you have it';
  }

  @override
  String get backupErrorNotABackup =>
      'This app didn’t write this file. Choose another one.';

  @override
  String get backupErrorWrongPassword =>
      'The password is wrong. If you are sure it is right, the file is damaged.';

  @override
  String get backupErrorDamaged =>
      'The file is damaged or incomplete and can’t be read.';

  @override
  String get backupErrorNewer =>
      'A newer version of the app wrote this file. Update the app to open it.';

  @override
  String get backupErrorNoKey =>
      'There is no key of a key identity in this file.';

  @override
  String get backupErrorWeak =>
      'This password is too easy to guess. Choose another one.';

  @override
  String get backupErrorUnreadable =>
      'This file can’t be read. If it’s in cloud storage, download it to the phone first, then choose it again.';

  @override
  String get backupErrorSecretReused =>
      'This is the recovery password you have now. Choose a new one.';
}
