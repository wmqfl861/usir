// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../generated/usir_error_codes.g.dart';
import '../common/common.dart';
import 'l10n/keys_localizations.dart';

/// The error codes of the core library about key identities
/// (`core/usir-ffi/src/api/security.rs`); those of the server are in
/// `UsirErrorCodes`.
abstract final class KeyErrorCodes {
  /// A key that is not registered yet waits on this phone.
  static const waiting = 'USIR_SECURITY_KEY_IDENTITY_EXISTS';

  /// The key on this phone cannot be read.
  static const unreadable = 'USIR_SECURITY_KEY_IDENTITY_UNREADABLE';

  /// A newer version of the app made the key on this phone.
  static const newer = 'USIR_SECURITY_KEY_IDENTITY_NEWER';

  /// The words are those of a key that has replaced an earlier one, and the
  /// server has nothing that shows whose it is.
  static const historyMissing = 'USIR_SECURITY_KEY_HISTORY_MISSING';

  /// The clock of this phone is wrong.
  static const clockWrong = 'USIR_SECURITY_CLOCK_WRONG';

  /// The account was deleted, or the operator of the server closed it.
  static const deactivated = 'M_USER_DEACTIVATED';

  /// The messages on this phone are of another account.
  static const otherAccount = 'USIR_LOGIN_OTHER_ACCOUNT';
}

/// Whether a backup that turned out to be [check] opens the account: now, or
/// once its new key is in place.
bool isGoodBackup(KeyBackupCheck check) => switch (check) {
  KeyBackupCheck.current || KeyBackupCheck.next => true,
  KeyBackupCheck.earlier || KeyBackupCheck.other => false,
};

/// What is wrong with a backup that turned out to be [check], and what helps:
/// null while it is good or nobody knows. [other] says it for the backup of
/// another account, and [canSave] that this phone can make a new one.
String? badBackupText(
  KeysLocalizations texts,
  KeyBackupCheck? check, {
  required String other,
  required bool canSave,
}) {
  final problem = switch (check) {
    KeyBackupCheck.earlier => texts.keysBackupEarlier,
    KeyBackupCheck.other => other,
    KeyBackupCheck.current || KeyBackupCheck.next || null => null,
  };
  if (problem == null || !canSave) return problem;
  return [problem, texts.keysBackupSaveAnother].join('\n');
}

/// What to tell the user when something about a key identity on [server]
/// failed. [registers] says that it was about a new account.
String keyErrorText(
  BuildContext context,
  UsirError error, {
  required String? server,
  bool registers = false,
}) {
  final texts = KeysLocalizations.of(context);
  return switch (error.code) {
    UsirErrorCodes.authKeyNotRegistered when server != null =>
      texts.keysErrorNotRegistered(server),
    UsirErrorCodes.authKeySuperseded => texts.keysErrorSuperseded,
    UsirErrorCodes.authMethodDisabled =>
      registers ? texts.keysErrorNoNew : texts.keysErrorDisabled,
    UsirErrorCodes.authInviteCodeRequired => texts.keysErrorInviteRequired,
    UsirErrorCodes.authInviteCodeInvalid => texts.keysErrorInviteInvalid,
    UsirErrorCodes.authKeyChainFull => texts.keysErrorChainFull,
    KeyErrorCodes.historyMissing when server != null =>
      texts.keysErrorHistoryMissing(server),
    KeyErrorCodes.clockWrong => texts.keysErrorClock,
    KeyErrorCodes.waiting => texts.keysErrorWaiting,
    KeyErrorCodes.newer => texts.keysNewer,
    KeyErrorCodes.deactivated => texts.keysErrorDeleted,
    KeyErrorCodes.otherAccount => texts.keysErrorOtherAccount,
    _ => errorText(context, error),
  };
}

/// The same for logging in with the key that is on this phone already
/// (`AuthApi.logInAgainWithKey`).
String storedKeyErrorText(BuildContext context, UsirError error) {
  final texts = KeysLocalizations.of(context);
  return switch (error.code) {
    UsirErrorCodes.authKeySuperseded => texts.keysErrorStoredSuperseded,
    KeyErrorCodes.unreadable => texts.keysErrorStoredUnreadable,
    _ => keyErrorText(context, error, server: null),
  };
}

/// The same for the new key that waits to replace the one of the account, or,
/// with [isUnderWay], is taking its place: the server may have it then.
String newKeyErrorText(
  BuildContext context,
  UsirError error, {
  bool isUnderWay = false,
}) {
  final texts = KeysLocalizations.of(context);
  return switch (error.code) {
    KeyErrorCodes.unreadable =>
      isUnderWay
          ? texts.keysReplacingLost
          : texts.keysReplaceLost(texts.keysReplaceDrop),
    _ => keyErrorText(context, error, server: null),
  };
}
