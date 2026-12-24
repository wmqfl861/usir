// SPDX-License-Identifier: AGPL-3.0-only

// Two people with an account on two servers of the development environment
// (tools/dev/env.sh up) meet in a community, each with the app on a real core
// library of its own: the same scenarios as in
// test/features/communities/scenario_test.dart.
//
// tests/e2e/wp8/ runs it, on this machine with the core library built for it.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';

import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/open_community.dart';
import '../test/support/clipboard.dart';
import '../test/support/core_harness.dart';
import '../test/support/dev_server.dart';

/// The other server of the development environment.
const _otherServer = 'hs2.usir.test';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(loadHostCore);

  testWidgets('people meet in a community that anybody can join', (
    tester,
  ) async {
    final now = DateTime.now().millisecondsSinceEpoch;
    final name = '周末爬山 $now';
    watchClipboard(tester);

    await _signUp(tester, 'owner$now', devServer);
    await makeOpenCommunity(tester, name: name);
    await copyCommunityLink(tester);

    await tester.pumpWidget(const SizedBox());
    await _signUp(tester, 'guest$now', _otherServer);
    await joinByLink(tester, name: name, asksFirst: true);
  });
}

/// Starts the app for somebody new, who signs up on [server].
Future<UsirApp> _signUp(WidgetTester tester, String who, String server) async {
  final core = (await tester.runAsync(_open))!;
  final address = '$who@example.org';
  await emailSignUp(
    tester,
    core,
    server: server,
    address: address,
    code: () => codeFromMail(address),
    isWhole: false,
  );
  return core;
}

/// Opens the core library on a directory of its own, as on a phone of its own.
Future<UsirApp> _open() async {
  final dir = await Directory.systemTemp.createTemp('usir-communities-test-');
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
