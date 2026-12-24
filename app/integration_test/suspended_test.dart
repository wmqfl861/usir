// SPDX-License-Identifier: AGPL-3.0-only

// The operator of a server of the development environment (tools/dev/env.sh
// up) suspends an account, and its owner finds out why in the app: the same
// scenario as in test/features/account/scenario_test.dart, on a real core
// library. Nothing tells the phone; it asks once the server has refused
// something.
//
// tests/e2e/wp10/app_suspended.py runs it on this machine, with a session of
// the operator (USIR_DEV_OPERATOR).

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';

import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/suspension.dart';
import '../test/support/core_harness.dart';
import '../test/support/dev_server.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(loadHostCore);

  testWidgets('somebody finds out why their account is suspended', (
    tester,
  ) async {
    final address =
        'suspended${DateTime.now().millisecondsSinceEpoch}@example.org';
    final core = (await tester.runAsync(_open))!;
    await emailSignUp(
      tester,
      core,
      server: devServer,
      address: address,
      code: () => codeFromMail(address),
    );
    final session = await tester.runAsync(() => core.sessionState().first);
    final userId = session!.userId!;

    const message = '你一直在催别人。\n要申诉就写信到 appeals@example.org。';
    await tester.runAsync(
      () => suspend(userId, reason: 'harassment', message: message),
    );
    addTearDown(() => endSuspension(userId));

    // The server refuses the name, so the one that others see comes back.
    const name = '小爬';
    Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
    await tap('tab.me');
    await tap('me.profile');
    await tap('profile.name');
    await typeWhenFound(tester, find.byKey(const Key('name.field')), name);
    await tap('name.save');
    await tapWhenFound(tester, find.byType(BackButton));
    await readWhySuspended(
      tester,
      reason: ReportReason.harassment,
      message: message,
    );
    await pumpUntilFound(tester, find.text('没有名字'));
    expect(find.text(name), findsNothing);
  });
}

/// Opens the core library on a directory of its own.
Future<UsirApp> _open() async {
  final dir = await Directory.systemTemp.createTemp('usir-suspended-test-');
  addTearDown(() => dir.delete(recursive: true));
  return UsirApp.open(
    config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
    host: HostServices(
      dataDir: dir.path,
      cacheDir: dir.path,
      foreground: true,
      network: NetworkKind.unknown,
    ),
  );
}
