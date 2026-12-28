// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "sign up with an email address and use the app", run against
// the mock core (test/) and on the phones, on the mock core and on the real
// one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/shell/system_services.dart';

import '../support/core_harness.dart';
import 'first_start.dart';
import 'new_account.dart';

/// Signs up with [address] on [server], or on the official one, with
/// [core], which has no account yet; [code] gets the code from the message.
/// Then starts using the account ([startUsing]). The phone does [system] for
/// the app.
Future<void> emailSignUp(
  WidgetTester tester,
  UsirApp core, {
  String? server,
  required String address,
  required Future<String> Function() code,
  SystemServices system = const NoSystemServices(),
}) async {
  await firstStart(tester, core, system: system);
  if (server != null) await chooseServer(tester, server);
  await goOnWithEmail(tester, address: address, code: code);
  await startUsing(tester);
}

/// Goes on with [address] on the first page: to its account, or to a new one.
/// [code] gets the code from the message.
Future<void> goOnWithEmail(
  WidgetTester tester, {
  required String address,
  required Future<String> Function() code,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> type(String key, String text) =>
      typeWhenFound(tester, find.byKey(Key(key)), text);

  await tap('welcome.email');
  await type('address.field', address);
  await tap('address.send');
  await pumpUntilFound(tester, find.byKey(const Key('code.field')));

  // With its last digit the code goes off on its own.
  await type('code.field', await code());
}
