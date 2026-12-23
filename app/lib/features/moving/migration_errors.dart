// SPDX-License-Identifier: AGPL-3.0-only

/// The error codes of the core library about moving from phone to phone
/// (`core/usir-ffi/src/api/backup.rs`).
abstract final class MigrationErrorCodes {
  /// The QR code is not of the phone that is taking the account over right
  /// now.
  static const otherPhone = 'USIR_BACKUP_MIGRATION_OTHER_PHONE';

  /// The two phones do not reach each other.
  static const notNearby = 'USIR_BACKUP_MIGRATION_NOT_NEARBY';

  /// What has connected is not the other phone of this account, or the digits
  /// were wrong three times: somebody may be posing as it.
  static const refused = 'USIR_BACKUP_MIGRATION_REFUSED';

  /// The connection broke while everything was on its way.
  static const interrupted = 'USIR_BACKUP_MIGRATION_INTERRUPTED';
}
