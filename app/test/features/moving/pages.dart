// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages about changing phones share.

import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

/// The old phone of the account, which has its encryption keys.
const oldPhone = AccountDevice(
  deviceId: 'OLD',
  name: 'iPhone 13',
  thisPhone: false,
  takingOver: false,
  verified: true,
);

/// What the user has kept for a new phone.
const recoveryKey = '${MockSecurityApi.recoveryKeyStart} 0001';
const recoveryPassword = 'correct horse battery';

/// The new phone, where the user has just logged in to a regular account
/// with [recovery]. The old one is still in use, unless [phase] says
/// otherwise.
MockUsirApp newPhoneOf({
  RecoveryState recovery = RecoveryState.key,
  SessionPhase phase = SessionPhase.takeoverPending,
}) => MockUsirApp(
  phone: MockPhone.regular(
    phase: phase,
    encryption: EncryptionState.notHeld,
    recovery: recovery,
    recoverySecret: switch (recovery) {
      RecoveryState.key || RecoveryState.unknown => recoveryKey,
      RecoveryState.password => recoveryPassword,
      RecoveryState.missing || RecoveryState.identityBackup => null,
    },
  ),
  security: MockSecurityApi(
    devices: [if (phase == SessionPhase.takeoverPending) oldPhone],
  ),
);

/// The QR code that the new phone shows, and the identifier in it.
const codeOfPhone = 'usir://m#1/new-phone';
const newPhoneId = 'JLAFKJWSCS';

/// The old phone, with a regular account or a key identity, while the new
/// one shows [codeOfPhone].
MockUsirApp oldPhoneOf({bool isKeyIdentity = false}) => MockUsirApp(
  phone: isKeyIdentity ? MockPhone.keyIdentity() : MockPhone.regular(),
  links: {codeOfPhone: const LinkTarget.migration(deviceId: newPhoneId)},
);

/// Whether the phone of [core] has the encryption keys of the account.
bool hasKeys(MockUsirApp core) =>
    core.phone.security.value.encryption == EncryptionState.ready;
