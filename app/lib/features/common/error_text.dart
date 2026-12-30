// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import 'l10n/common_localizations.dart';

/// Error codes of the core library that mean the same in every part of the
/// app (`usir_types::error::codes`, `usir_types::archive::codes` and
/// `usir_types::secret_store::codes`); the codes of the servers are in
/// `UsirErrorCodes`.
abstract final class CoreErrorCodes {
  /// The operation did not finish in time.
  static const timeout = 'USIR_CLIENT_TIMEOUT';

  /// Nothing goes to the server or comes from it for now: messages move from
  /// phone to phone or come in from a file, or the account starts anew.
  static const closed = 'USIR_CLIENT_CLOSED';

  /// The operator of the user's server has suspended the account.
  static const suspended = 'M_USER_SUSPENDED';

  /// The archive's key is not on this phone.
  static const archiveKeyMissing = 'USIR_ARCHIVE_KEY_MISSING';

  /// The archive, or a part of it, cannot be read.
  static const archiveUnreadable = 'USIR_ARCHIVE_UNREADABLE';

  /// A newer version of the app wrote the archive.
  static const archiveTooNew = 'USIR_ARCHIVE_TOO_NEW';

  /// The phone has no space left; nothing was written.
  static const archiveStorageFull = 'USIR_ARCHIVE_STORAGE_FULL';

  /// The file of a message is damaged, on this phone or in the backup file
  /// that the user reads.
  static const archiveFileDamaged = 'USIR_ARCHIVE_FILE_DAMAGED';

  /// Another process kept the archive locked; nothing was written.
  static const archiveBusy = 'USIR_ARCHIVE_BUSY';

  /// Not of the core library but of the phone, which could not write a file
  /// (`SystemErrorCodes`).
  static const fileNotWritten = 'USIR_APP_FILE_NOT_WRITTEN';

  /// The phone is locked, and a secret can only be read once the user has
  /// unlocked it.
  static const secretLocked = 'USIR_SECRET_STORE_LOCKED';

  /// A secret on this phone is lost for good.
  static const secretLost = 'USIR_SECRET_STORE_LOST';

  /// The certificate of the server is not good at the time that this phone
  /// has: the phone's date is wrong, or the certificate has expired.
  static const certificateDate = 'USIR_CLIENT_CERTIFICATE_DATE';

  /// The server of somebody else does not answer the account's own, or there
  /// is none of that name.
  static const otherServerUnreachable = 'USIR_MATRIX_OTHER_SERVER_UNREACHABLE';
}

/// What to tell the user about [error], from its code where that means the
/// same everywhere, and from its kind otherwise.
///
/// A page knows better what some codes mean for it. It looks at those first
/// and leaves the rest to this function:
///
/// ```dart
/// String inviteErrorText(BuildContext context, UsirError error) =>
///     switch (error.code) {
///       UsirErrorCodes.authInviteCodeInvalid => texts.inviteCodeInvalid,
///       _ => errorText(context, error),
///     };
/// ```
///
/// [UsirError.message] is for developers and never shown.
String errorText(BuildContext context, UsirError error) {
  final texts = CommonLocalizations.of(context);
  switch (error.code) {
    case CoreErrorCodes.timeout:
      return texts.commonErrorTimeout;
    case CoreErrorCodes.closed:
      return texts.commonErrorResting;
    case CoreErrorCodes.suspended:
      return texts.commonErrorSuspended;
    case CoreErrorCodes.archiveKeyMissing:
      return texts.commonErrorArchiveKeyMissing;
    case CoreErrorCodes.archiveUnreadable:
      return texts.commonErrorArchiveUnreadable;
    case CoreErrorCodes.archiveTooNew:
      return texts.commonErrorArchiveTooNew;
    case CoreErrorCodes.archiveStorageFull:
      return texts.commonErrorStorageFull;
    case CoreErrorCodes.archiveBusy:
      return texts.commonErrorArchiveBusy;
    case CoreErrorCodes.fileNotWritten:
      return texts.commonErrorFileNotWritten;
    case CoreErrorCodes.secretLocked:
      return texts.commonErrorPhoneLocked;
    case CoreErrorCodes.secretLost:
      return texts.commonErrorSecretLost;
    case CoreErrorCodes.certificateDate:
      return texts.commonErrorCertificateDate;
    case CoreErrorCodes.otherServerUnreachable:
      return texts.commonErrorOtherServer;
  }
  final wait = retryAfter(error);
  return switch (error.kind) {
    ErrorKind.network => texts.commonErrorNetwork,
    ErrorKind.unavailable =>
      wait == null
          ? texts.commonErrorUnavailable
          : texts.commonErrorUnavailableWait(waitText(context, wait)),
    ErrorKind.rateLimited =>
      wait == null
          ? texts.commonErrorRateLimited
          : texts.commonErrorRateLimitedWait(waitText(context, wait)),
    ErrorKind.unauthorized => texts.commonErrorUnauthorized,
    ErrorKind.forbidden => texts.commonErrorForbidden,
    ErrorKind.notFound => texts.commonErrorNotFound,
    ErrorKind.conflict => texts.commonErrorConflict,
    ErrorKind.invalidInput => texts.commonErrorInvalidInput,
    ErrorKind.unsupported => texts.commonErrorUnsupported,
    ErrorKind.cancelled => texts.commonErrorCancelled,
    ErrorKind.internal => texts.commonErrorInternal(error.code),
  };
}

/// How long to wait before trying again, if [error] says so and it is not
/// over already.
Duration? retryAfter(UsirError error) {
  final ms = error.retryAfterMs;
  if (ms == null || ms <= BigInt.zero) return null;
  return Duration(milliseconds: ms.toInt());
}

/// [wait] in words, such as "5 minutes": rounded up, so that trying again
/// after it is never too early.
String waitText(BuildContext context, Duration wait) {
  final texts = CommonLocalizations.of(context);
  int up(int unit) => (wait.inMilliseconds / unit).ceil();
  if (wait <= const Duration(minutes: 1)) {
    return texts.commonWaitSeconds(up(Duration.millisecondsPerSecond));
  }
  if (wait <= const Duration(hours: 1)) {
    return texts.commonWaitMinutes(up(Duration.millisecondsPerMinute));
  }
  if (wait <= const Duration(days: 2)) {
    return texts.commonWaitHours(up(Duration.millisecondsPerHour));
  }
  return texts.commonWaitDays(up(Duration.millisecondsPerDay));
}
