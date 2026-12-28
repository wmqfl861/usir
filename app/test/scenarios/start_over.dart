// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "set up the encryption of the account anew", run against the
// mock core (test/) and on the phones, on the mock core and on the real one
// with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';
import 'see_own_account.dart';

/// Gives the account that the shell shows, which logs in with Google and keeps
/// a recovery key, new encryption keys: with a recovery password in place of
/// that key, which it gives, and after the user has been to Google once more.
/// Contacts can tell: its QR code is another one.
Future<String> startOver(WidgetTester tester) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> type(String key, String text) =>
      typeWhenFound(tester, find.byKey(Key(key)), text);

  const password = 'seven boats at midnight';
  final before = await seeOwnCode(tester);
  await scrollTo(tester, find.byKey(const Key('me.account')));
  await tap('me.account');
  await pumpUntilFound(tester, find.text('恢复密钥'));
  await tap('account.reset');
  await tap('reset.ownPassword');
  await type('newPassword.typed', password);
  await type('newPassword.again', password);
  await tap('recovery.set');
  await tap('service.go');
  await tap('reset.done');
  await pumpUntilFound(tester, find.text('恢复密码'));
  await tapWhenFound(tester, find.byType(BackButton));

  expect(await seeOwnCode(tester), isNot(before));
  return password;
}
