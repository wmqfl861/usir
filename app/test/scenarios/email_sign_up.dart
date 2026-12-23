// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "sign up with an email address and use the app", run against
// the mock core (test/) and on the phones (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/backup/made_up_secret.dart';

import '../support/core_harness.dart';
import 'first_start.dart';
import 'three_tabs.dart';

/// Signs up with [address] on the official server of [core], which has no
/// account yet; [code] gets the code from the message. Keeps a recovery key,
/// then goes through the three tabs.
Future<void> emailSignUp(
  WidgetTester tester,
  UsirApp core, {
  required String address,
  required Future<String> Function() code,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await firstStart(tester, core);
  await pumpUntilFound(tester, find.byKey(const Key('welcome.email')));
  await tester.tap(find.byKey(const Key('welcome.email')));
  await pumpUntilFound(tester, find.byKey(const Key('address.field')));

  // The page is there before it has come to its place.
  await tester.pumpAndSettle();
  await tester.enterText(find.byKey(const Key('address.field')), address);
  await tester.pump();
  await tester.tap(find.byKey(const Key('address.send')));
  await pumpUntilFound(tester, find.byKey(const Key('code.field')));

  // With its last digit the code goes off on its own.
  await tester.enterText(find.byKey(const Key('code.field')), await code());
  await pumpUntilFound(tester, find.text('账号建好了'));
  await tap('newAccount.next');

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

  // The pages above the tabs close.
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  await visitTabs(tester, core);
}
