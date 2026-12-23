// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import '../../generated/usir_error_codes.g.dart';
import '../generated/api/app.dart';
import '../generated/api/auth.dart';
import '../generated/api/error.dart';
import '../generated/api/security.dart';
import 'mock_security.dart';
import 'mock_support.dart';

/// The errors of signing up and in with a key identity that [MockAuthApi]
/// throws besides those of every module ([MockErrors]) and
/// [MockSecurityErrors]: codes of the server, as
/// `core/usir-ffi/src/api/auth.rs` lists them.
abstract final class MockKeyIdentityErrors {
  /// No account of the server has this key.
  static const notRegistered = UsirError(
    kind: ErrorKind.notFound,
    code: UsirErrorCodes.authKeyNotRegistered,
    message: 'no account of this server has this key (mock core)',
  );

  /// The account has replaced this key.
  static const superseded = UsirError(
    kind: ErrorKind.unauthorized,
    code: UsirErrorCodes.authKeySuperseded,
    message: 'the account has replaced this key (mock core)',
  );

  /// The account was deleted.
  static const deactivated = UsirError(
    kind: ErrorKind.forbidden,
    code: 'M_USER_DEACTIVATED',
    message: 'the account was deleted (mock core)',
  );

  /// The server asks for an invite code.
  static const inviteCodeRequired = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.authInviteCodeRequired,
    message: 'this server asks for an invite code (mock core)',
  );

  /// The server does not take this invite code.
  static const inviteCodeInvalid = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.authInviteCodeInvalid,
    message: 'the server does not take this invite code (mock core)',
  );
}

/// The mock of [Reauth], on fake data in memory: the second verification
/// before a sensitive operation. WP7 adds a fake here for every function
/// that WP3 gives the Rust object.
class MockReauth with MockOpaque implements Reauth {
  MockReauth(this._goOn);

  final FutureOr<void> Function() _goOn;

  /// Whether the user is verified, and the operation done.
  bool isVerified = false;

  /// The user is verified: goes on with the operation that asked for it,
  /// as the core library does.
  Future<void> verified() async {
    if (isVerified) return;
    await _goOn();
    isVerified = true;
  }
}

/// The mock of [AuthApi], on fake data in memory. WP3 adds a fake here
/// for every function it gives the Rust object; those of key identities are
/// WP4's.
///
/// Whoever logs in is then on [phone], which also holds the keys that the
/// servers know ([MockPhone.serverKeys]).
class MockAuthApi with MockOpaque implements AuthApi {
  /// The phone; [MockUsirApp] puts its own here.
  MockPhone phone = MockPhone();

  /// The invite codes that the server takes; `null` when it asks for none.
  Set<String>? inviteCodes;

  /// The key identity that waits on this phone to be registered.
  MockNewKey? unregistered;

  /// What reading a stored key identity fails with:
  /// [MockSecurityErrors.keyIdentityUnreadable] or
  /// [MockSecurityErrors.keyIdentityNewer].
  UsirError? storedKeyError;

  void _throwStoredKeyError() {
    final error = storedKeyError;
    if (error != null) throw error;
  }

  @override
  MnemonicCheck checkMnemonic({required String text}) =>
      MockMnemonics.check(text);

  @override
  List<String> completeMnemonicWord({required String prefix}) =>
      MockMnemonics.complete(prefix);

  @override
  Future<NewKey> createKeyIdentity({
    required String server,
    required MnemonicLanguage language,
  }) async {
    if (phone.session.value.phase != SessionPhase.signedOut ||
        !RegExp(r'^[a-z0-9.:\[\]-]+$').hasMatch(server)) {
      throw MockErrors.invalidInput;
    }
    _throwStoredKeyError();
    if (unregistered != null) throw MockSecurityErrors.keyIdentityExists;
    final key = phone.freshKey();
    return unregistered = MockNewKey(
      phone: phone,
      userId: MockPhone.accountOf(key, server),
      key: key,
      language: language,
    );
  }

  @override
  Future<NewKey?> unregisteredKeyIdentity() async {
    _throwStoredKeyError();
    return unregistered;
  }

  @override
  Future<void> discardKeyIdentity() async {
    if (phone.key != null) throw MockSecurityErrors.keyIdentityInUse;
    if (storedKeyError == MockSecurityErrors.keyIdentityNewer) {
      throw MockSecurityErrors.keyIdentityNewer;
    }
    storedKeyError = null;
    unregistered = null;
  }

  @override
  Future<void> registerKeyIdentity({String? inviteCode}) async {
    _throwStoredKeyError();
    final waiting = unregistered;
    if (waiting == null) throw MockSecurityErrors.noKeyIdentity;
    if (!waiting.isBackedUp) throw MockSecurityErrors.backupUnchecked;
    phone.throwServerError();
    final codes = inviteCodes;
    if (codes != null) {
      if (inviteCode == null) throw MockKeyIdentityErrors.inviteCodeRequired;
      if (!codes.contains(inviteCode)) {
        throw MockKeyIdentityErrors.inviteCodeInvalid;
      }
    }
    final userId = waiting.userId();
    phone.serverKeys[userId] = [waiting.key];
    unregistered = null;
    phone.signIn(userId, key: waiting.key);
  }

  @override
  Future<void> logInWithMnemonic({
    required String server,
    required String mnemonic,
  }) async {
    final key = MockMnemonics.keyOf(mnemonic);
    _throwStoredKeyError();
    if (unregistered != null) throw MockSecurityErrors.keyIdentityExists;
    phone.signInWithKey(key, server);
  }
}
