// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "delete the account", run against the mock core (test/) and on
// the phones, on the mock core and on the real one with a real server
// (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';

/// Deletes the key identity that the shell shows, for good, and what the
/// phone has of it: the app begins anew.
Future<void> deleteKeyIdentity(WidgetTester tester) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('tab.me');
  await scrollTo(tester, find.byKey(const Key('me.delete')));
  await tap('me.delete');
  await tap('messages.delete');
  await tap('delete.go');
  // Its key signs: no code is sent, and nothing but this question comes
  // between the user and the end of the account.
  await tap('dialog.confirm');
  await tap('deleted.done');
  await pumpUntilFound(tester, find.byKey(const Key('welcome.server')));
}
