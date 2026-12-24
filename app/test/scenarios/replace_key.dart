// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "somebody has seen the 12 words: replace the key, and log in
// with the new one", run against the mock core (test/) and on the phones, on
// the mock core and on the real one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';
import 'first_start.dart';
import 'log_out.dart';
import 'see_own_account.dart';

const _password = 'nine lamps along the pier';

/// Replaces the key of the key identity that the shell shows, and keeps a key
/// file of the new one. The QR code has the new one in it.
///
/// Then the user logs out and deletes everything on the phone. The [words] of
/// before do not log in any more, and the key file brings the account back.
Future<void> replaceKey(
  WidgetTester tester, {
  required List<String> words,
  String? server,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> type(String key, String text) =>
      typeWhenFound(tester, find.byKey(Key(key)), text);

  final before = await seeOwnCode(tester);
  await scrollTo(tester, find.byKey(const Key('me.account')));
  await tap('me.account');
  await tap('account.replaceKey');
  await tap('replaceKey.make');
  await tap('keys.file');
  await type('newPassword.typed', _password);
  await type('newPassword.again', _password);
  await tap('keyFile.save');
  await tap('keyFile.pick');
  await type('keyFile.password', _password);
  await tap('keyFile.check');
  await tap('replaceKey.go');
  // The passphrases of both keys: each takes an emulator some ten seconds.
  await pumpUntilFound(tester, find.text('新的密钥换好了'), attempts: 3000);
  await tap('replaceKey.done');
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
  expect(find.byKey(const Key('banner.keyReplacement')), findsNothing);
  final after = await seeOwnCode(tester);
  expect(after, isNot(before));

  await logOutAndDelete(tester);
  if (server != null) await chooseServer(tester, server);
  await tap('welcome.key');
  await tap('keys.logIn');
  await type('keys.mnemonic', words.join(' '));
  await tap('keys.logInWithWords');
  await pumpUntilFound(tester, find.textContaining('这份备份已经作废'));

  await tap('keys.logInWithFile');
  await tap('file.pick');
  await type('file.password', _password);
  await tap('file.open');
  await tap('keyFile.logIn');
  await tap('moving.start');
  await tap('dialog.confirm');
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  expect(await seeOwnCode(tester), after);
}
