// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "start without an account", run against the mock core
// (test/), the real core library on this machine (test/host_core/) and on
// the phones (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/features/account/server_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/core_harness.dart';

/// Starts the shell in Chinese on [core], which has no account, and on a
/// phone that does [system] for it: the first page is the way in, on the
/// official server.
Future<void> firstStart(
  WidgetTester tester,
  UsirApp core, {
  SystemServices system = const NoSystemServices(),
}) async {
  await showApp(tester, core, system: system);
  await pumpUntilFound(tester, find.text('官方服务器'));
  expect(find.text(UsirConstants.officialServerName), findsOneWidget);
  expect(find.byKey(const Key('tab.messages')), findsNothing);
}

/// Shows the app on a phone with [core] that does [system] for it, in place
/// of the one that was there.
Future<void> showApp(
  WidgetTester tester,
  UsirApp core, {
  SystemServices system = const NoSystemServices(),
}) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpWidget(
    UsirShell(core: core, system: system, locale: const Locale('zh')),
  );
}

/// Chooses the self-hosted server [name] on the first page. The app asks it
/// what it is like before the user can take it.
Future<void> chooseServer(WidgetTester tester, String name) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('welcome.server');
  await tap('server.own');
  await typeWhenFound(tester, find.byKey(const Key('server.name')), name);
  await tap('server.go');
  await pumpUntilFound(tester, find.byType(OwnServerPage));
  await scrollTo(tester, find.byKey(const Key('server.use')));
  await tap('server.use');
  await pumpUntilFound(
    tester,
    find.descendant(
      of: find.byKey(const Key('welcome.server')),
      matching: find.text(name),
    ),
  );
}
