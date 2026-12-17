// SPDX-License-Identifier: AGPL-3.0-only

// The shell against the mock core.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../scenarios/three_tabs.dart';
import '../support/core_harness.dart';

void main() {
  setUpAll(installThrowingCore);

  testWidgets('starts and goes through the three tabs', (tester) async {
    await threeTabs(tester, MockUsirApp());
  });

  testWidgets('the Me tab follows the session state', (tester) async {
    final core = MockUsirApp();
    await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
    await tester.tap(find.byKey(const Key('tab.me')));
    await pumpUntilFound(tester, find.text('未登录'));

    core.session.value = const SessionState(
      phase: SessionPhase.signedIn,
      userId: '@alice:usir.test',
    );
    await pumpUntilFound(tester, find.text('已登录：@alice:usir.test'));

    core.session.value = const SessionState(phase: SessionPhase.readOnly);
    await pumpUntilFound(tester, find.text('只读：这台设备不能再发送'));
  });

  testWidgets('speaks English', (tester) async {
    await tester.pumpWidget(
      UsirShell(core: MockUsirApp(), locale: const Locale('en')),
    );
    await pumpUntilFound(tester, find.text('No private chats yet'));
    expect(find.text('Messages'), findsWidgets);
    expect(find.text('Communities'), findsOneWidget);
    expect(find.text('Me'), findsOneWidget);
  });

  testWidgets('tells the core when the app goes to the background', (
    tester,
  ) async {
    final core = MockUsirApp();
    await tester.pumpWidget(UsirShell(core: core));
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    expect(core.foreground, isFalse);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    expect(core.foreground, isTrue);
  });
}
