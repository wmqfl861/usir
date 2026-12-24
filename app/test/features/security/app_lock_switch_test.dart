// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/features/me/me_page.dart';
import 'package:usir_app/features/security/locked_page.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';

void main() {
  setUpAll(installThrowingCore);

  final row = key('me.appLock');

  testWidgets('the user unlocks before it is on', (tester) async {
    final phone = MockPhone.regular();
    await showOn(tester, phone, const MePage());
    final system = systemOf(tester);
    expect(switchIn(tester, row), (false, true));

    system.owner = OwnerCheck.closed;
    await tapOn(tester, row);
    expect(system.ownerReasons, ['打开 App 锁']);
    expect(settingsOf(phone).appLock, isFalse);
    expect(switchIn(tester, row), (false, true));

    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, row);
    expect(settingsOf(phone).appLock, isTrue);
    expect(switchIn(tester, row), (true, true));
    // They have just unlocked, and are not asked once more.
    expect(find.byType(LockedPage), findsNothing);
    leaveApp(tester);
    await comeBack(tester);
    expect(system.ownerReasons, ['打开 App 锁', '打开 App 锁', '解锁 U社']);
  });

  testWidgets('says what else it does on older phones with Android', (
    tester,
  ) async {
    await showOn(tester, MockPhone.regular(), const MePage());
    expect(find.textContaining('每次打开 App，先用指纹'), findsOneWidget);
    expect(
      find.textContaining('不能截屏'),
      defaultTargetPlatform == TargetPlatform.android
          ? findsOneWidget
          : findsNothing,
    );
  }, variant: TargetPlatformVariant.mobile());

  testWidgets('a phone without a screen lock needs one first', (tester) async {
    final phone = MockPhone.regular();
    await showOn(tester, phone, const MePage());
    systemOf(tester).owner = OwnerCheck.noScreenLock;
    await tapOn(tester, row);
    expect(find.text('先给手机设一个锁屏密码'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));
    expect(settingsOf(phone).appLock, isFalse);
    expect(switchIn(tester, row), (false, true));
  });

  group('when it is on', () {
    Future<(MockPhone, FakeSystem)> start(WidgetTester tester) async {
      final phone = MockPhone.regular();
      final core = await showOn(tester, phone, const MePage());
      await core.settingsApi.setAppLock(value: true);
      await settle(tester);
      expect(switchIn(tester, row), (true, true));
      return (phone, systemOf(tester));
    }

    testWidgets('nobody else can turn it off', (tester) async {
      final (phone, system) = await start(tester);
      system.owner = OwnerCheck.closed;
      await tapOn(tester, row);
      expect(system.ownerReasons.last, '关掉 App 锁');
      expect(settingsOf(phone).appLock, isTrue);
      expect(switchIn(tester, row), (true, true));

      system.owner = OwnerCheck.confirmed;
      await tapOn(tester, row);
      expect(settingsOf(phone).appLock, isFalse);
      expect(switchIn(tester, row), (false, true));
    });

    testWidgets('it can be turned off once the screen lock is gone', (
      tester,
    ) async {
      final (phone, system) = await start(tester);
      system.owner = OwnerCheck.noScreenLock;
      await tapOn(tester, row);
      expect(settingsOf(phone).appLock, isFalse);
    });
  });
}
