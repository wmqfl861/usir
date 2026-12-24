// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "sign up with an email address and use the app", run against
// the mock core (test/) and on the phones, on the mock core and on the real
// one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/backup/made_up_secret.dart';

import '../support/core_harness.dart';
import 'first_start.dart';
import 'three_tabs.dart';

/// Signs up with [address] on [server], or on the official one, with
/// [core], which has no account yet; [code] gets the code from the message.
/// Keeps a recovery key, then goes through the three tabs.
///
/// The real core library cannot do all of it yet: see [visitTabs] for
/// [isWhole], without which the recovery key is left for later.
Future<void> emailSignUp(
  WidgetTester tester,
  UsirApp core, {
  String? server,
  required String address,
  required Future<String> Function() code,
  bool isWhole = true,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> type(String key, String text) =>
      typeWhenFound(tester, find.byKey(Key(key)), text);

  await firstStart(tester, core);
  if (server != null) await chooseServer(tester, server);
  await tap('welcome.email');
  await type('address.field', address);
  await tap('address.send');
  await pumpUntilFound(tester, find.byKey(const Key('code.field')));

  // With its last digit the code goes off on its own.
  await type('code.field', await code());
  await pumpUntilFound(tester, find.text('账号建好了'));
  await tap('newAccount.next');

  if (isWhole) {
    await _keepRecoveryKey(tester);
  } else {
    await tap('recovery.later');
    await tap('dialog.confirm');
  }

  // The pages above the tabs close.
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  await visitTabs(tester, isWhole: isWhole);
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
