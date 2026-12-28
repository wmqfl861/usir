// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';
import 'package:intl/intl.dart';

import '../../core_api/generated/api/error.dart';
import '../../shell/system_services.dart';
import '../common/common.dart';
import 'l10n/backup_localizations.dart';

/// The error codes of the core library about backup files and key files
/// (`core/usir-ffi/src/api/backup.rs` and `security.rs`).
abstract final class BackupErrorCodes {
  /// This is no backup file of this app.
  static const notABackup = 'USIR_BACKUP_NOT_A_BACKUP';

  /// The password is wrong, or the first bytes of the file were changed.
  static const wrongPassword = 'USIR_BACKUP_WRONG_PASSWORD';

  /// The file is not complete, was changed, or goes on as this app never
  /// writes it. What comes before that is good.
  static const damaged = 'USIR_BACKUP_DAMAGED';

  /// The file does not begin as this app writes them: nothing in it can be
  /// used.
  static const malformed = 'USIR_BACKUP_MALFORMED';

  /// A newer version of the app wrote the file.
  static const newerFormat = 'USIR_BACKUP_NEWER_FORMAT';

  /// This phone does not have the memory right now that a password takes.
  static const noMemory = 'USIR_BACKUP_NO_MEMORY';

  /// The file can only be read here, and not imported.
  static const notOwn = 'USIR_BACKUP_NOT_OWN';

  /// The file holds no key of a key identity.
  static const noKey = 'USIR_BACKUP_NO_KEY';

  /// This phone has no space for all pictures, voice messages and files of a
  /// backup. Everything else of it is here, or would fit into the file to be
  /// exported.
  static const filesDoNotFit = 'USIR_BACKUP_FILES_DO_NOT_FIT';

  /// The key of the account is only half replaced, and nothing can be
  /// exported until that is done.
  static const keyHalfReplaced = 'USIR_MATRIX_KEY_ROTATION_UNDER_WAY';

  /// The password for a new file is too easy to guess.
  static const passwordWeak = 'USIR_SECURITY_PASSWORD_WEAK';

  /// The account has or had the new recovery password already, or the user
  /// has typed it on this phone to get the account back.
  static const secretReused = 'USIR_SECURITY_RECOVERY_SECRET_REUSED';
}

/// What to tell the user when a backup file or a key file could not be
/// chosen, opened or written, or a recovery password was refused.
String backupErrorText(BuildContext context, UsirError error) {
  final texts = BackupLocalizations.of(context);
  return switch (error.code) {
    // Nothing that the app writes is as large as what it was looking for
    // at most.
    BackupErrorCodes.notABackup ||
    SystemErrorCodes.fileTooLarge => texts.backupErrorNotABackup,
    SystemErrorCodes.fileUnreadable => texts.backupErrorUnreadable,
    BackupErrorCodes.wrongPassword => texts.backupErrorWrongPassword,
    BackupErrorCodes.damaged ||
    BackupErrorCodes.malformed => texts.backupErrorDamaged,
    BackupErrorCodes.newerFormat => texts.backupErrorNewer,
    BackupErrorCodes.noMemory => texts.backupErrorNoMemory,
    BackupErrorCodes.notOwn => texts.backupErrorNotOwn,
    BackupErrorCodes.keyHalfReplaced => texts.backupErrorHalfReplaced,
    BackupErrorCodes.noKey => texts.backupErrorNoKey,
    BackupErrorCodes.passwordWeak => texts.backupErrorWeak,
    BackupErrorCodes.secretReused => texts.backupErrorSecretReused,
    _ => errorText(context, error),
  };
}

/// [time] in the name of a file: the day, written so that the files are in
/// order by it, whatever the language.
String fileDay(DateTime time) => DateFormat('yyyy-MM-dd', 'en').format(time);
