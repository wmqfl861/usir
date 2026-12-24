// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "delete the account", run against the mock core (test/) and on
// the phones, on the mock core and on the real one with a real server
// (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';

/// Deletes the key identity that the shell shows, for good, and what the
/// phone has of it: the app begins anew.
///
/// Its key signs: no code is sent, and nothing but one question comes between
/// the user and the end of the account.
Future<void> deleteKeyIdentity(WidgetTester tester) =>
    _delete(tester, last: 'dialog.confirm');

/// The same for an account that logs in with Google. The user goes there
/// once more.
Future<void> deleteGoogleAccount(WidgetTester tester) =>
    _delete(tester, last: 'service.go');

Future<void> _delete(WidgetTester tester, {required String last}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('tab.me');
  await scrollTo(tester, find.byKey(const Key('me.delete')));
  await tap('me.delete');
  await tap('messages.delete');
  await tap('delete.go');
  await tap(last);
  await tap('deleted.done');
  await pumpUntilFound(tester, find.byKey(const Key('welcome.server')));
}
