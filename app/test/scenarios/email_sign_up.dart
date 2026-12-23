// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "sign up with an email address and use the app", run against
// the mock core (test/) and on the phones (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';

import '../support/core_harness.dart';
import 'first_start.dart';
import 'three_tabs.dart';

/// Signs up with [address] on the official server of [core], which has no
/// account yet; [code] gets the code from the message. Then goes through the
/// three tabs.
Future<void> emailSignUp(
  WidgetTester tester,
  UsirApp core, {
  required String address,
  required Future<String> Function() code,
}) async {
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
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const Key('newAccount.go')));
  await visitTabs(tester, core);
}
