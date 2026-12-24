// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "see that the backup of a key identity is right", run against
// the mock core (test/) and on the phones, on the mock core and on the real
// one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';

/// Types [words], the 12 that the user wrote down for the key identity of the
/// shell, and is told that they are its backup.
Future<void> checkWords(WidgetTester tester, List<String> words) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('tab.me');
  await scrollTo(tester, find.byKey(const Key('me.account')));
  await tap('me.account');
  await tap('account.checkWords');
  await typeWhenFound(
    tester,
    find.byKey(const Key('keys.mnemonic')),
    words.join(' '),
  );
  await tap('keys.checkWords');
  await pumpUntilFound(tester, find.text('它打得开这个账号。继续收在别人看不到的地方。'));
  await tap('dialog.ok');

  await pumpUntilFound(tester, find.byKey(const Key('account.checkWords')));
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
}
