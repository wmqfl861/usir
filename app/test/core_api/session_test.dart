// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/session.dart';

void main() {
  test('a phone is logged in to a suspended account, too', () {
    final loggedIn = [
      for (final phase in SessionPhase.values)
        if (SessionState(phase: phase).isLoggedIn) phase,
    ];
    expect(loggedIn, [SessionPhase.signedIn, SessionPhase.takeoverPending]);
    final reasons = [
      for (final reason in SessionReason.values)
        if (SessionState(
          phase: SessionPhase.readOnly,
          reason: reason,
        ).isLoggedIn)
          reason,
    ];
    expect(reasons, [SessionReason.accountSuspended]);
  });

  test('there is time to appeal until the very end of it', () {
    const suspension = AccountSuspension(sinceMs: 1000, appealUntilMs: 5000);
    expect(suspension.since.toUtc(), DateTime.utc(1970, 1, 1, 0, 0, 1));
    expect(suspension.appealUntil.difference(suspension.since).inSeconds, 4);
    for (final (now, canAppeal) in [(4999, true), (5000, false)]) {
      withClock(
        Clock.fixed(DateTime.fromMillisecondsSinceEpoch(now)),
        () => expect(suspension.canAppeal, canAppeal, reason: '$now'),
      );
    }
  });
}
