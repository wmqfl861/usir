// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../shell/navigation.dart';
import 'code_reauth_page.dart';
import 'service_reauth_page.dart';

/// What the user confirms with a second verification, in words.
class ReauthTexts {
  const ReauthTexts({
    required this.heading,
    required this.intro,
    required this.action,
    this.describe,
    this.guardIntro,
    this.guardForgotten,
  });

  /// What it is, and what comes of it.
  final String heading;
  final String intro;

  /// The same in a word or two, as the label of the button that does it.
  final String action;

  /// What to tell the user when it failed for a reason of its own; null for
  /// the reasons that are those of the verification.
  final String? Function(BuildContext context, UsirError error)? describe;

  /// Why it takes the login passphrase, too, and what helps whoever has
  /// forgotten that, for the one thing that asks for it: deleting the
  /// account.
  final String? guardIntro;
  final String? guardForgotten;
}

/// Has the user show once more that the account is theirs, the way they log
/// in to it, before what [reauth] stands for, which the core library does
/// then. True once it is done, even if that ended the session and the app
/// closed the pages; false when the user went back.
///
/// The functions of the core library that need this give a [Reauth] and
/// have done nothing yet. For a key identity they give none: its key
/// vouches for it.
Future<bool> verifyAgain(
  BuildContext context, {
  required Reauth reauth,
  required ReauthTexts texts,
}) async {
  Future<void>? last;
  void onVerify(Future<void> verifying) => last = verifying;
  await openPage<void>(context, switch (reauth.identity()) {
    LoginIdentity_Email() || LoginIdentity_Phone() => CodeReauthPage(
      reauth: reauth,
      texts: texts,
      onVerify: onVerify,
    ),
    LoginIdentity_Google() || LoginIdentity_Apple() => ServiceReauthPage(
      reauth: reauth,
      texts: texts,
      onVerify: onVerify,
    ),
    LoginIdentity_Key() => throw ArgumentError(
      'nobody verifies a key identity a second time',
    ),
  });
  // When the app closed the page, the answer may still be on its way.
  try {
    await last;
    return last != null;
  } on Object {
    // The page has shown why.
    return false;
  }
}
