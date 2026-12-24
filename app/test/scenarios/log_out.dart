// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "log out and delete everything", run against the mock core
// (test/) and on the phones, on the mock core and on the real one with a real
// server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';

/// Logs out of the account that the shell shows, and deletes what the phone
/// has of it: the app begins anew.
Future<void> logOutAndDelete(WidgetTester tester) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('tab.me');
  await scrollTo(tester, find.byKey(const Key('me.logOut')));
  await tap('me.logOut');
  await tap('messages.delete');
  await tap('logOut.go');
  await tap('dialog.confirm');
  await pumpUntilFound(tester, find.byKey(const Key('welcome.server')));
}
