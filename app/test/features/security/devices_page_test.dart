// SPDX-License-Identifier: AGPL-3.0-only

// The devices that are logged in to the account, and removing one.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/code_reauth_page.dart';
import 'package:usir_app/features/account/service_reauth_page.dart';
import 'package:usir_app/features/security/device_page.dart';
import 'package:usir_app/features/security/devices_page.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

int _ago(Duration time) => pictureTime.subtract(time).millisecondsSinceEpoch;

final _here = AccountDevice(
  deviceId: 'HERE',
  name: 'Pixel 9',
  thisPhone: true,
  takingOver: false,
  verified: true,
  lastSeenAtMs: _ago(Duration.zero),
);

final _old = AccountDevice(
  deviceId: 'OLD',
  name: 'iPhone 13',
  thisPhone: false,
  takingOver: false,
  verified: true,
  lastSeenAtMs: _ago(const Duration(days: 26, hours: 3)),
);

/// A new phone that is logging in right now.
final _new = AccountDevice(
  deviceId: 'NEW',
  name: 'Galaxy S26',
  thisPhone: false,
  takingOver: true,
  verified: false,
  lastSeenAtMs: _ago(const Duration(minutes: 1)),
);

/// One that somebody logged in on without saying what it is.
const _unknown = AccountDevice(
  deviceId: 'UNKNOWN',
  thisPhone: false,
  takingOver: false,
  verified: false,
);

/// The phone of a regular account that logs in with [login], or of a key
/// identity, with [others] logged in besides it.
MockUsirApp _core({
  List<AccountDevice> others = const [],
  LoginIdentity login = MockPhone.defaultIdentity,
  bool isKeyIdentity = false,
}) => MockUsirApp(
  phone: isKeyIdentity
      ? MockPhone.keyIdentity(key: 1)
      : MockPhone.regular(loginIdentity: login),
  security: MockSecurityApi(devices: [_here, ...others]),
);

List<String> _left(MockUsirApp core) => [
  for (final device in core.securityApi.deviceList) device.deviceId,
];

/// Shows the page of [core], which was opened from another one.
Future<void> _start(WidgetTester tester, MockUsirApp core) =>
    withClock(Clock.fixed(pictureTime), () async {
      await tester.pumpWidget(
        UsirShell(
          key: UniqueKey(),
          core: core,
          system: FakeSystem(core),
          locale: const Locale('zh'),
          home: const DevicesPage(),
        ),
      );
      await settle(tester);
    });

Finder _row(AccountDevice device) => key('device.${device.deviceId}');

/// Opens [device] and begins to remove it.
Future<void> _remove(WidgetTester tester, AccountDevice device) async {
  await tapOn(tester, _row(device));
  await tapOn(tester, key('device.remove'));
}

void main() {
  setUpGoldens();

  pageGolden(
    'devices',
    core: () => _core(others: [_new, _old, _unknown]),
    page: () => const DevicesPage(),
  );

  pageGolden('devices_only_this', core: _core, page: () => const DevicesPage());

  pageGolden(
    'device',
    core: _core,
    page: () => DevicePage(device: _old),
  );

  pageGolden(
    'device_new',
    core: _core,
    page: () => DevicePage(device: _new),
  );

  pageGolden(
    'device_unknown_key',
    core: () => _core(isKeyIdentity: true),
    page: () => const DevicePage(device: _unknown),
  );

  pageGolden(
    'device_remove_key',
    core: () => _core(isKeyIdentity: true),
    page: () => DevicePage(device: _old),
    act: (tester) => tapOn(tester, key('device.remove')),
  );

  testWidgets('lists this phone first, and says what the others are', (
    tester,
  ) async {
    await _start(tester, _core(others: [_new, _old, _unknown]));
    expect(find.text('这台手机'), findsOneWidget);
    expect(find.text('Pixel 9'), findsOneWidget);
    expect(find.text('最近在线：2026年6月5日 11:30'), findsOneWidget);
    expect(find.text('正在登录这个账号\n没有验证过'), findsOneWidget);
    expect(find.text('没有名字的设备'), findsOneWidget);
    expect(find.text('最近在线：没有记录\n没有验证过'), findsOneWidget);
  });

  testWidgets('a name cannot say more than a name', (tester) async {
    const stranger = AccountDevice(
      deviceId: 'STRANGER',
      name: 'Pixel 9\n最近在线：2026年7月1日 14:30\u202e',
      thisPhone: false,
      takingOver: false,
      verified: false,
    );
    await _start(tester, _core(others: [stranger]));
    expect(find.text('Pixel 9 最近在线：2026年7月1日 14:30'), findsOneWidget);
    await tapOn(tester, _row(stranger));
    expect(find.text('Pixel 9 最近在线：2026年7月1日 14:30'), findsOneWidget);
  });

  testWidgets('one is removed after the user gives a code', (tester) async {
    final core = _core(others: [_new, _old]);
    await _start(tester, core);
    await _remove(tester, _old);
    expect(find.byType(CodeReauthPage), findsOneWidget);
    expect(find.textContaining('照样看得到'), findsOneWidget);
    expect(_left(core), ['HERE', 'NEW', 'OLD']);

    await tapOn(tester, key('reauth.send'));
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    expect(_left(core), ['HERE', 'NEW']);
    expect(find.byType(DevicesPage), findsOneWidget);
    expect(find.byType(DevicePage), findsNothing);
    expect(find.text('设备已经移除'), findsOneWidget);
    expect(_row(_old), findsNothing);
    expect(_row(_new), findsOneWidget);
  });

  testWidgets('with Google where the account logs in with it', (tester) async {
    final core = _core(
      others: [_old],
      login: const LoginIdentity.google(email: 'me@example.org'),
    );
    await _start(tester, core);
    await _remove(tester, _old);
    expect(find.byType(ServiceReauthPage), findsOneWidget);
    await tapOn(tester, key('service.go'));
    expect(_left(core), ['HERE']);
    expect(find.byType(DevicesPage), findsOneWidget);
    expect(find.text('没有别的设备登录着这个账号。'), findsOneWidget);
  });

  testWidgets('whoever goes back has removed nothing', (tester) async {
    final core = _core(others: [_old]);
    await _start(tester, core);
    await _remove(tester, _old);
    await goBack(tester);
    expect(find.byType(DevicePage), findsOneWidget);
    await goBack(tester);
    expect(_left(core), ['HERE', 'OLD']);
    expect(_row(_old), findsOneWidget);
    expect(find.text('设备已经移除'), findsNothing);
  });

  testWidgets('a key identity is asked once more, and that is it', (
    tester,
  ) async {
    final core = _core(others: [_unknown], isKeyIdentity: true);
    await _start(tester, core);
    await tapOn(tester, _row(_unknown));
    expect(find.textContaining('有人拿到了你的 12 个词'), findsOneWidget);
    await tapOn(tester, key('device.remove'));
    expect(find.textContaining('也能用密钥再登录'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(_left(core), ['HERE', 'UNKNOWN']);

    await tapOn(tester, key('device.remove'));
    await tapOn(tester, agree);
    expect(_left(core), ['HERE']);
    expect(find.byType(DevicesPage), findsOneWidget);
    expect(find.text('设备已经移除'), findsOneWidget);
  });

  testWidgets('one that is gone already', (tester) async {
    final core = _core(others: [_old]);
    await _start(tester, core);
    core.securityApi.deviceList.remove(_old);
    await _remove(tester, _old);
    expect(find.text('这台设备已经不在这个账号里了。'), findsOneWidget);
    expect(find.byType(CodeReauthPage), findsNothing);
  });

  testWidgets('says why there is no list, and asks again', (tester) async {
    final core = _core(others: [_old])..phone.serverError = MockErrors.offline;
    await _start(tester, core);
    expect(find.textContaining('网络'), findsOneWidget);
    core.phone.serverError = null;
    await tapOn(tester, key('page.retry'));
    expect(_row(_old), findsOneWidget);

    core.phone.serverError = MockErrors.offline;
    await _remove(tester, _old);
    expect(find.textContaining('网络'), findsOneWidget);
    expect(find.byType(CodeReauthPage), findsNothing);
  });

  testWidgets('shows a new phone as soon as it begins to log in', (
    tester,
  ) async {
    final core = _core();
    await _start(tester, core);
    expect(_row(_new), findsNothing);
    core.securityApi.deviceList.add(_new);
    core.phone.showNewPhone(NewPhone(deviceId: _new.deviceId, name: _new.name));
    await settle(tester);
    expect(_row(_new), findsOneWidget);

    // The list stays while the server does not answer.
    core.phone.serverError = MockErrors.offline;
    core.phone.showNewPhone(null);
    await settle(tester);
    expect(_row(_new), findsOneWidget);
    expect(find.textContaining('网络'), findsOneWidget);
  });
}
