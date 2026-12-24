// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "start with an account and go through the three tabs", run
// against the mock core (test/) and on the phones (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/core_harness.dart';

/// Starts the shell in Chinese on [core], which has an account, and visits
/// every tab.
Future<void> threeTabs(WidgetTester tester, UsirApp core) async {
  await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
  await visitTabs(tester);
}

/// Visits every tab of a new account.
///
/// Without [isWhole] the core library does not know the user's own name and
/// picture, as the real one does not yet.
Future<void> visitTabs(WidgetTester tester, {bool isWhole = true}) async {
  await pumpUntilFound(tester, find.text('还没有私聊'));

  await tester.tap(find.byKey(const Key('tab.communities')));
  await pumpUntilFound(tester, find.text('还没有加入社群'));
  expect(find.text('还没有私聊'), findsNothing);

  await tester.tap(find.byKey(const Key('tab.me')));
  await pumpUntilFound(tester, find.text('我的二维码'));
  if (isWhole) {
    await pumpUntilFound(tester, find.byKey(const Key('me.profile')));
  }

  await tester.tap(find.byKey(const Key('tab.messages')));
  await pumpUntilFound(tester, find.text('还没有私聊'));
}
