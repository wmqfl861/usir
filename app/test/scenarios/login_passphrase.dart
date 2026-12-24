// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "set a login passphrase and change it", run against the mock
// core (test/) and on the phones, on the mock core and on the real one with
// a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';

/// Gives the account that the shell shows, which logs in with codes, a login
/// passphrase and then another one: for that the user shows once more that
/// the account is theirs. [code] gets the code from the message.
Future<void> changeLoginPassphrase(
  WidgetTester tester, {
  required Future<String> Function() code,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> type(String key, String text) =>
      typeWhenFound(tester, find.byKey(Key(key)), text);
  Future<void> give(String passphrase) async {
    await tap('guard.set');
    await type('guard.typed', passphrase);
    await type('guard.again', passphrase);
    await tap('guard.go');
  }

  await tap('tab.me');
  await scrollTo(tester, find.byKey(const Key('me.account')));
  await tap('me.account');
  await tap('account.guard');
  await give('open sesame 1');
  final isSet = find.byKey(const Key('guard.remove'));
  await pumpUntilFound(tester, isSet);

  await give('open barley 2');
  await tapUntilFound(
    tester,
    find.byKey(const Key('reauth.send')),
    find.byKey(const Key('code.field')),
  );
  // With its last digit the code goes off on its own, and the pages close.
  await type('code.field', await code());
  await pumpUntilFound(tester, isSet);

  for (final row in ['account.guard', 'me.account']) {
    await tapWhenFound(tester, find.byType(BackButton));
    await pumpUntilFound(tester, find.byKey(Key(row)));
  }
}
