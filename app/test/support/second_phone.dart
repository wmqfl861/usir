// SPDX-License-Identifier: AGPL-3.0-only

import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

/// Another phone on the mock core library, without an account, that reaches
/// the same servers as the phone of [first]. An account is on one of the two at
/// a time, as the real servers see to it: whoever logs in to it on the other
/// one takes it over from there, unless they give up or are stopped.
MockUsirApp secondPhone(MockUsirApp first) {
  final second = MockUsirApp(
    phone: MockPhone(
      servers: [...first.phone.servers.values],
      serverKeys: first.phone.serverKeys,
    ),
  );
  _tell(first, second, 'SECOND');
  _tell(second, first, 'FIRST');
  return second;
}

/// Tells the phone of [core] what becomes of the account on that of [other],
/// a device of the account called [deviceId].
void _tell(MockUsirApp core, MockUsirApp other, String deviceId) {
  final phone = core.phone;
  other.session.stream().listen((there) {
    final here = phone.session.value;
    final isOnBoth = there.userId != null && there.userId == here.userId;
    switch (there.phase) {
      case SessionPhase.takeoverPending:
        phone.inUseElsewhere.add(there.userId!);
        if (!isOnBoth || here.phase != SessionPhase.signedIn) return;
        core.securityApi.deviceList.add(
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
        core.securityApi.deviceList.removeWhere((d) => d.deviceId == deviceId);
        if (here.newPhone != null) phone.showNewPhone(null);
    }
  });
}
