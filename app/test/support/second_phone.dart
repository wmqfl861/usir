// SPDX-License-Identifier: AGPL-3.0-only

import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

/// Another phone on the mock core library, without an account, that reaches
/// the same servers as the phone of [first], with the communities of its
/// account. An account is on one of the two at a time, as the real servers see
/// to it: whoever logs in to it on the other one takes it over from there,
/// unless they give up or are stopped. Meanwhile the two can verify each other,
/// and everything can go from one to the other.
MockUsirApp secondPhone(MockUsirApp first) {
  final second = MockUsirApp(
    phone: MockPhone(
      servers: [...first.phone.servers.values],
      serverKeys: first.phone.serverKeys,
    ),
    communities: first.communitiesApi,
  );
  _tell(first, second, 'SECOND');
  _tell(second, first, 'FIRST');
  _verify(first, second);
  _move(first, second);
  return second;
}

/// Tells the phone of [core] what becomes of the account on that of [other],
/// a device of the account called [deviceId].
void _tell(MockUsirApp core, MockUsirApp other, String deviceId) {
  final phone = core.phone;
  final devices = core.securityApi.deviceList;
  other.session.stream().listen((there) {
    devices.removeWhere((device) => device.deviceId == deviceId);
    final here = phone.session.value;
    final isOnBoth = there.userId != null && there.userId == here.userId;
    switch (there.phase) {
      case SessionPhase.takeoverPending:
        phone.inUseElsewhere.add(there.userId!);
        if (!isOnBoth || here.phase != SessionPhase.signedIn) return;
        devices.add(
          AccountDevice(
            deviceId: deviceId,
            thisPhone: false,
            takingOver: true,
            verified: false,
          ),
        );
        phone.showNewPhone(NewPhone(deviceId: deviceId));
      case SessionPhase.signedIn:
        phone.inUseElsewhere.add(there.userId!);
        devices.add(
          AccountDevice(
            deviceId: deviceId,
            thisPhone: false,
            takingOver: false,
            verified:
                other.phone.security.value.encryption == EncryptionState.ready,
          ),
        );
        // It is about this phone, which is still at it.
        if (!isOnBoth || there.newPhone != null) return;
        if (here.phase == SessionPhase.takeoverPending) {
          phone.endSession(SessionReason.takeoverEnded);
        } else if (here.phase == SessionPhase.signedIn) {
          phone.endSession(SessionReason.deviceGone);
        }
      case SessionPhase.signedOut ||
          SessionPhase.readOnly ||
          SessionPhase.archiveUnavailable:
        phone.inUseElsewhere.clear();
        if (here.newPhone != null) phone.showNewPhone(null);
    }
  });
}

/// Has each of the two phones hear when the other one asks to be verified, and
/// what the user says there about the emoji that both show then.
void _verify(MockUsirApp first, MockUsirApp second) {
  late MockDeviceVerification asked;
  void connect(MockUsirApp core, MockUsirApp other, String deviceId) =>
      core.securityApi.onVerification = (verification) {
        if (verification.state is VerificationState_Waiting) {
          asked = verification;
          other.securityApi.verificationRequested(
            VerificationRequest(requestId: 'emoji', deviceId: deviceId),
          );
        } else {
          asked.accept();
          _follow(asked, verification);
          _follow(verification, asked);
        }
      };
  connect(first, second, 'FIRST');
  connect(second, first, 'SECOND');
}

/// Tells [there] what the user says on the phone of [here].
void _follow(MockDeviceVerification there, MockDeviceVerification here) =>
    here.states().listen((state) {
      switch (state) {
        case VerificationState_Waiting() || VerificationState_Compare():
          break;
        case VerificationState_WaitingForOther() || VerificationState_Done():
          there.confirmOnOther();
        case VerificationState_Ended(:final differed):
          there.end(differed: differed);
      }
    });

/// Has the old one of the two phones know the QR code that the new one shows,
/// and everything go over once the user has typed the digits there.
void _move(MockUsirApp first, MockUsirApp second) {
  const digits = '482913';
  late MockMigration waiting;
  void connect(MockUsirApp core, MockUsirApp other, String deviceId) =>
      core.backupApi.onMigration = (migration) {
        if (migration.state case MigrationState_ShowQrCode(:final code)) {
          waiting = migration;
          other.links[code.content] = LinkTarget.migration(deviceId: deviceId);
          return;
        }
        migration.connect(digits: digits);
        waiting
          ..connect(digits: digits)
          ..states().listen((state) {
            if (state is! MigrationState_Transferring) return;
            waiting.finish();
            migration.finish();
            // The account rests here until it is on the other phone.
            core.connectionNow.value = Connection.connecting;
          });
      };
  connect(first, second, 'FIRST');
  connect(second, first, 'SECOND');
}
