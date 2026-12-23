// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/auth.dart';

/// What the pages of one login share.
class LoginDraft {
  const LoginDraft({
    required this.server,
    required this.inviteCode,
    required this.onLoggedIn,
  });

  /// The server that the user chose.
  final ServerInfo server;

  /// The invite code, where [server] asks new accounts for one. It stays
  /// when the user goes back and tries another way.
  final TextEditingController inviteCode;

  /// Takes what a login ended with. The page that logged in may be gone by
  /// then: the app closes the pages when the session changes.
  final ValueChanged<LoginOutcome> onLoggedIn;

  /// The invite code for the core library: `null` where the server asks for
  /// none, or the user gave none because they have an account.
  String? get givenInviteCode {
    final code = inviteCode.text.trim();
    return server.inviteCodeRequired && code.isNotEmpty ? code : null;
  }
}
