// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/auth.dart';
import '../backup/opened_backup.dart';

/// What a login ended with.
class LoggedIn {
  const LoggedIn(this.outcome, {this.backup});

  /// Whether the account is new.
  final LoginOutcome outcome;

  /// The backup file that the user has logged in with, if there are messages
  /// in it, too. Whoever needs it after the call that gives them this holds
  /// it.
  final OpenedBackup? backup;
}

/// What the pages of one login share.
class LoginDraft {
  const LoginDraft({
    required this.server,
    required TextEditingController this.inviteCode,
    required this.onLoggedIn,
  });

  /// Logging in again to the account that was on this phone, the way it
  /// always did: there is no other one, and nothing to sign up for.
  const LoginDraft.again({required this.server})
    : inviteCode = null,
      onLoggedIn = _ignore;

  static void _ignore(LoggedIn result) {}

  /// The server that the user chose, or that the account is on.
  final ServerInfo server;

  /// The invite code, where [server] asks new accounts for one. It stays
  /// when the user goes back and tries another way.
  final TextEditingController? inviteCode;

  /// Takes what a login ended with. The page that logged in may be gone by
  /// then: the app closes the pages when the session changes.
  final ValueChanged<LoggedIn> onLoggedIn;

  /// Whether this is [LoginDraft.again].
  bool get isAgain => inviteCode == null;

  /// Whether the pages ask for an invite code.
  bool get asksForInviteCode => !isAgain && server.inviteCodeRequired;

  /// The invite code for the core library: `null` where nobody asks for one,
  /// or the user gave none because they have an account.
  String? get givenInviteCode =>
      asksForInviteCode ? inviteCodeIn(inviteCode) : null;
}

/// The invite code in [field]; `null` when the user gave none.
String? inviteCodeIn(TextEditingController? field) {
  final code = field?.text.trim() ?? '';
  return code.isEmpty ? null : code;
}
