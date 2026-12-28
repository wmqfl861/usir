// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "sign up with a Google account and use the app", run against
// the mock core (test/) and on the phones, on the mock core and on the real
// one with a real server (integration_test/).

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/shell/system_services.dart';

import '../support/core_harness.dart';
import 'first_start.dart';
import 'new_account.dart';

/// A phone without a component for Google or Apple: the user logs in there in
/// the browser, and comes back with a link.
class LoginInBrowser extends NoSystemServices {
  /// [_linkFrom] gives the link with which the login page at an address sends
  /// the user back.
  LoginInBrowser(this._linkFrom);

  final Future<String> Function(Uri page) _linkFrom;
  final _links = StreamController<String>();

  @override
  Stream<String> get openedLinks => _links.stream;

  @override
  Future<LoginPage> openLoginPage(String url) async {
    _links.add(await _linkFrom(Uri.parse(url)));
    return LoginPage.opened;
  }
}

/// Signs up on [server], or on the official one, with [core], which has no
/// account yet: the user logs in to Google in [browser], comes back to the
/// app, and says that the account is theirs. Then starts using the account
/// ([startUsing]).
Future<void> googleSignUp(
  WidgetTester tester,
  UsirApp core, {
  required LoginInBrowser browser,
  String? server,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await firstStart(tester, core, system: browser);
  if (server != null) await chooseServer(tester, server);
  await tap('welcome.google');
  await logInWithGoogle(tester);
  await startUsing(tester);
}

/// Logs in to Google in the browser, on the page of the app that asks for it,
/// and says that the account is theirs.
Future<void> logInWithGoogle(WidgetTester tester) async {
  await tapWhenFound(tester, find.byKey(const Key('service.go')));
  await tapWhenFound(tester, find.byKey(const Key('service.logIn')));
}
