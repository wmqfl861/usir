// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "sign up with a Google account and use the app", run against
// the mock core (test/) and on the phones, on the mock core and on the real
// one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/shell/system_services.dart';

import '../support/core_harness.dart';
import '../support/phone_links.dart';
import 'first_start.dart';
import 'new_account.dart';

/// A phone without a component for Google or Apple: the user logs in there in
/// the browser, and comes back with a link.
class LoginInBrowser extends NoSystemServices with PhoneLinks {
  /// [_linkFrom] gives the link with which the login page at an address sends
  /// the user back.
  LoginInBrowser(this._linkFrom);

  final Future<String> Function(Uri page) _linkFrom;

  /// Whether the user stays on the next page until [comeBack].
  bool staysOpen = false;
  String? _link;

  @override
  Future<LoginPage> openLoginPage(String url) async {
    _link = await _linkFrom(Uri.parse(url));
    if (!staysOpen) comeBack();
    return LoginPage.opened;
  }

  /// The page sends the user back to the app, and starts it if it is closed.
  void comeBack() {
    staysOpen = false;
    openLink(_link!);
  }
}

/// Signs up on [server], or on the official one, with [core], which has no
/// account yet: the user logs in to Google in [browser], comes back to the
/// app, and says that the account is theirs. Then starts using the account
/// ([startUsing]). With [reopen], which opens the core library once more, the
/// phone ends the app while the user is at Google, and coming back starts it.
Future<void> googleSignUp(
  WidgetTester tester,
  UsirApp core, {
  required LoginInBrowser browser,
  String? server,
  Future<UsirApp> Function()? reopen,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await firstStart(tester, core, system: browser);
  if (server != null) await chooseServer(tester, server);
  await tap('welcome.google');
  if (reopen == null) {
    await logInWithGoogle(tester);
  } else {
    browser.staysOpen = true;
    await tap('service.go');
    await pumpUntilFound(tester, find.byKey(const Key('service.openAgain')));
    await tester.pumpWidget(const SizedBox());
    browser.comeBack();
    await showApp(tester, await reopen(), system: browser);
    await tap('service.logIn');
  }
  await startUsing(tester);
}

/// Logs in to Google in the browser, on the page of the app that asks for it,
/// and says that the account is theirs.
Future<void> logInWithGoogle(WidgetTester tester) async {
  await tapWhenFound(tester, find.byKey(const Key('service.go')));
  await tapWhenFound(tester, find.byKey(const Key('service.logIn')));
}
