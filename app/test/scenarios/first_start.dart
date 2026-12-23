// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "start without an account", run against the mock core
// (test/), the real core library on this machine (test/host_core/) and on
// the phones (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/core_harness.dart';

/// Starts the shell in Chinese on [core], which has no account: the first
/// page is the way in, on the official server.
Future<void> firstStart(WidgetTester tester, UsirApp core) async {
  await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
  await pumpUntilFound(tester, find.text('官方服务器'));
  expect(find.text(UsirConstants.officialServerName), findsOneWidget);
  expect(find.byKey(const Key('tab.messages')), findsNothing);
}
