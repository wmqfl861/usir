// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "set up the encryption of the account anew", run against the
// mock core (test/) and on the phones, on the mock core and on the real one
// with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/core_harness.dart';

/// Gives the account that the shell shows, which logs in with Google and keeps
/// a recovery key, new encryption keys: with a recovery password in place of
/// that key, and after the user has been to Google once more. Contacts can
/// tell: its QR code is another one.
Future<void> startOver(WidgetTester tester) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> type(String key, String text) =>
      typeWhenFound(tester, find.byKey(Key(key)), text);

  final before = await _ownCode(tester);
  await tap('me.account');
  await pumpUntilFound(tester, find.text('恢复密钥'));
  await tap('account.reset');
  await tap('reset.ownPassword');
  await type('newPassword.typed', 'seven boats at midnight');
  await type('newPassword.again', 'seven boats at midnight');
  await tap('recovery.set');
  await tap('service.go');
  await tap('reset.done');
  await pumpUntilFound(tester, find.text('恢复密码'));
  await tapWhenFound(tester, find.byType(BackButton));

  expect(await _ownCode(tester), isNot(before));
}

/// What the QR code of the account says, from the page "Me".
Future<String> _ownCode(WidgetTester tester) async {
  await tapWhenFound(tester, find.byKey(const Key('tab.me')));
  await scrollTo(tester, find.byKey(const Key('me.code')));
  await tapWhenFound(tester, find.byKey(const Key('me.code')));
  final image = find.byKey(const Key('code.image'));
  await pumpUntilFound(tester, image);
  final code = tester.widget<QrCodeImage>(image).data;
  await tapWhenFound(tester, find.byType(BackButton));
  await scrollTo(tester, find.byKey(const Key('me.account')));
  return code;
}
