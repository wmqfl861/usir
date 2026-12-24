// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';

import 'generated/api/app.dart';

/// What the app asks of a session besides its phase.
extension SessionLogin on SessionState {
  /// Whether this phone is logged in to the account. A suspended account is,
  /// though it can only be read: its messages still come, it can log out, be
  /// backed up, move to another phone and be deleted.
  bool get isLoggedIn => switch (phase) {
    SessionPhase.signedIn || SessionPhase.takeoverPending => true,
    SessionPhase.readOnly => isSuspended,
    SessionPhase.signedOut || SessionPhase.archiveUnavailable => false,
  };

  /// Whether the operator of the server has suspended the account.
  bool get isSuspended => reason == SessionReason.accountSuspended;
}

/// The times of a suspension.
extension SuspensionTimes on AccountSuspension {
  /// When it began.
  DateTime get since => DateTime.fromMillisecondsSinceEpoch(sinceMs);

  /// Until when the user can appeal.
  DateTime get appealUntil =>
      DateTime.fromMillisecondsSinceEpoch(appealUntilMs);

  /// Whether they still can.
  bool get canAppeal => clock.now().isBefore(appealUntil);
}
