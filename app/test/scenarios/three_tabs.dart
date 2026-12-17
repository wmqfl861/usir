// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "start and go through the three tabs", run against the mock
// core (test/), the real core library on this machine (test/host_core/)
// and on the phones (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/core_harness.dart';

/// Starts the shell on [core] in Chinese and visits every tab. The Me tab
/// must show the first session state that [core] reports: a fresh core has
/// no account.
Future<void> threeTabs(WidgetTester tester, UsirApp core) async {
  await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
  await pumpUntilFound(tester, find.text('还没有私聊'));

  await tester.tap(find.byKey(const Key('tab.communities')));
  await pumpUntilFound(tester, find.text('还没有加入社群'));
  expect(find.text('还没有私聊'), findsNothing);

  await tester.tap(find.byKey(const Key('tab.me')));
  await pumpUntilFound(tester, find.text('未登录'));
  expect(find.text('核心库 ${core.coreVersion()}'), findsOneWidget);

  await tester.tap(find.byKey(const Key('tab.messages')));
  await pumpUntilFound(tester, find.text('还没有私聊'));
}
