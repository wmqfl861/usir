// SPDX-License-Identifier: AGPL-3.0-only

// What comes after signing up with an address or a login service, run
// against the mock core (test/) and on the phones, on the mock core and on
// the real one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/backup/made_up_secret.dart';

import '../support/core_harness.dart';
import 'three_tabs.dart';

/// The account is there: keeps a recovery key, then goes through the three
/// tabs.
///
/// Without [keepsRecoveryKey] that is left for later: the real core library
/// cannot make one yet.
Future<void> startUsing(
  WidgetTester tester, {
  required bool keepsRecoveryKey,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await pumpUntilFound(tester, find.text('账号建好了'));
  await tap('newAccount.next');

  if (keepsRecoveryKey) {
    await _keepRecoveryKey(tester);
  } else {
    await tap('recovery.later');
    await tap('dialog.confirm');
  }

  // The pages above the tabs close.
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  await visitTabs(tester);
}

Future<void> _keepRecoveryKey(WidgetTester tester) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('recovery.makeKey');
  final shown = find.byKey(const Key('recovery.key'));
  await pumpUntilFound(tester, shown);
  await tester.pumpAndSettle();
  final recoveryKey = tester.widget<MadeUpSecret>(shown).secret;
  await tester.enterText(
    find.byKey(const Key('recovery.end')),
    TypeBackField.endOf(recoveryKey),
  );
  // The core library makes the account's encryption identity first.
  await pumpUntilFound(
    tester,
    find.byWidgetPredicate(
      (widget) =>
          widget is UsirButton &&
          widget.key == const Key('recovery.set') &&
          widget.onPressed != null,
    ),
  );
  await tap('recovery.set');
}
