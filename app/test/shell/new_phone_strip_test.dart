// SPDX-License-Identifier: AGPL-3.0-only

// The strip above every page while another phone is logging in.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/backup/backup_page.dart';
import 'package:usir_app/features/me/me_page.dart';
import 'package:usir_app/features/moving/verification_request_page.dart';
import 'package:usir_app/features/security/devices_page.dart';
import 'package:usir_app/features/security/new_phone_page.dart';
import 'package:usir_app/shell/all_sent.dart';
import 'package:usir_app/shell/connection_watch.dart';
import 'package:usir_app/shell/session_gate.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/fake_system.dart';
import '../support/page_goldens.dart';
import '../support/read_aloud.dart';
import '../support/taps.dart';

const _other = NewPhone(deviceId: 'NEW', name: 'Galaxy S26');

/// What it asks this phone for.
const _request = VerificationRequest(
  requestId: 'request',
  deviceId: 'NEW',
  deviceName: 'Galaxy S26',
);

/// The QR code that it shows, for everything to go there.
const _code = 'usir://m#1/new-phone';

final _strip = key('newPhone.strip');
final _asked = key('newPhone.request');

MockUsirApp _core() =>
    MockUsirApp(phone: MockPhone.regular()..showNewPhone(_other));

/// Starts the app with the three tabs, or with [home].
Future<void> _start(
  WidgetTester tester,
  MockUsirApp core, {
  FakeSystem? system,
  ThemeMode mode = ThemeMode.light,
  Widget home = const SessionGate(),
}) => withClock(Clock.fixed(pictureTime), () async {
  await tester.pumpWidget(
    UsirShell(
      core: core,
      system: system ?? FakeSystem(core),
      locale: const Locale('zh'),
      themeMode: mode,
      home: home,
    ),
  );
  await settle(tester);
});

/// Goes from the button [from] to the QR code of the other phone, and has
/// everything go there.
Future<void> _send(WidgetTester tester, String from) async {
  await tapOn(tester, key(from));
  systemOf(tester).showCode(_code);
  await settle(tester);
  await tapOn(tester, key('send.go'));
}

/// What the strip says.
String _said(WidgetTester tester) => tester
    .widget<Text>(find.descendant(of: _strip, matching: find.byType(Text)))
    .data!;

const _logsIn = '另一台手机正在登录你的账号';
const _allSent = '都传过去了，去新手机上点“开始使用”';

void main() {
  setUpGoldens();

  pageGolden(
    'new_phone_strip',
    core: _core,
    page: () => const MePage(),
    opened: false,
  );

  pageGolden(
    'new_phone_strip_sent',
    core: _core,
    page: () => const MePage(),
    opened: false,
    act: (tester) async {
      AllSent.note(tester.element(find.byType(MePage)), _other.deviceId);
      await settle(tester);
    },
  );

  testWidgets('is above every page, and gone with the other phone', (
    tester,
  ) async {
    final core = _core();
    await _start(tester, core);
    expect(_strip, findsOneWidget);
    await tapOn(tester, key('tab.me'));
    expect(_strip, findsOneWidget);
    await tapOn(tester, key('me.profile'));
    expect(_strip, findsOneWidget);

    core.phone.showNewPhone(null);
    await settle(tester);
    expect(_strip, findsNothing);

    core.phone.showNewPhone(_other);
    await settle(tester);
    expect(_strip, findsOneWidget);
  });

  testWidgets('screen readers find it, too', (tester) async {
    const strip = '另一台手机正在登录你的账号';
    await _start(tester, _core());
    expect(announced(tester), [strip]);
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.profile'));
    expect(readAloud(tester).take(3), [strip, '返回', '个人资料']);
  });

  testWidgets('opens the page about it, and makes room for that', (
    tester,
  ) async {
    final core = _core();
    await _start(tester, core);
    await tapOn(tester, _strip);
    expect(find.byType(NewPhonePage), findsOneWidget);
    expect(_strip, findsNothing);

    // The other phone goes on all the same.
    await goBack(tester);
    expect(find.byType(NewPhonePage), findsNothing);
    expect(_strip, findsOneWidget);

    // Not any more once the user has seen that it is over.
    await tapOn(tester, _strip);
    core.phone.showNewPhone(null);
    await settle(tester);
    await tapOn(tester, key('newPhone.done'));
    expect(find.byType(NewPhonePage), findsNothing);
    expect(_strip, findsNothing);
  });

  testWidgets('is there again when the app closed the page about it', (
    tester,
  ) async {
    final core = _core();
    await _start(tester, core);
    await tapOn(tester, _strip);
    expect(find.byType(NewPhonePage), findsOneWidget);
    final session = core.session.value;

    // Another first page, and the account is back.
    core.session.value = const SessionState(
      phase: SessionPhase.archiveUnavailable,
      reason: SessionReason.archiveDamaged,
    );
    await settle(tester);
    expect(find.byType(NewPhonePage), findsNothing);
    expect(_strip, findsNothing);
    core.session.value = session;
    await settle(tester);
    expect(_strip, findsOneWidget);
  });

  testWidgets('says to go on there once everything is on that phone', (
    tester,
  ) async {
    final core = _core()
      ..links[_code] = LinkTarget.migration(deviceId: _other.deviceId);
    await _start(tester, core);
    await tapOn(tester, _strip);
    await _send(tester, 'newPhone.send');
    core.backupApi.migrations.single.finish();
    await settle(tester);
    await tapOn(tester, key('migration.done'));
    expect(find.text('都传过去了'), findsOneWidget);
    expect(key('newPhone.send'), findsNothing);
    // Whoever has just learnt that it is not theirs can still keep it out.
    expect(find.text('不是你？'), findsOneWidget);
    await goBack(tester);
    expect(_said(tester), _allSent);
    expect(announced(tester), [_allSent]);

    // The account rests here until that phone has it, and nobody waits.
    core.connectionNow.value = Connection.connecting;
    await tester.pump(ConnectionWatch.patience);
    await settle(tester);
    expect(key('banner.connection'), findsNothing);

    // Everything goes on here when that one does not want it.
    core.phone.showNewPhone(null);
    await settle(tester);
    expect(_strip, findsNothing);
    expect(key('banner.connection'), findsOneWidget);

    // The next one has nothing yet.
    core.phone.showNewPhone(const NewPhone(deviceId: 'NEXT'));
    await settle(tester);
    expect(_said(tester), _logsIn);
  });

  testWidgets('says that it logs in while everything goes once more', (
    tester,
  ) async {
    final core = _core()
      ..links[_code] = LinkTarget.migration(deviceId: _other.deviceId);
    await _start(tester, core, home: const BackupPage());
    await _send(tester, 'backup.send');
    core.backupApi.migrations.last.finish();
    await settle(tester);
    expect(_said(tester), _allSent);
    await tapOn(tester, key('migration.done'));

    await _send(tester, 'backup.send');
    expect(_said(tester), _logsIn);
    core.backupApi.migrations.last.finish(error: MockErrors.cancelled);
    await settle(tester);
    expect(_said(tester), _logsIn);
  });

  group('when the other phone waits for this one', () {
    testWidgets('leads to where the user says that it is them', (tester) async {
      final core = _core();
      await _start(tester, core);
      core.securityApi.verificationRequested(_request);
      await settle(tester);
      expect(find.text('有一台手机在等你确认'), findsOneWidget);
      expect(_strip, findsNothing);
      await tapOn(tester, _asked);
      expect(find.byType(VerificationRequestPage), findsOneWidget);
      expect(_asked, findsNothing);
      expect(_strip, findsNothing);

      // Whoever leaves it can come back.
      await goBack(tester);
      await tapOn(tester, _asked);
      await tapOn(tester, key('request.me'));
      // Nothing is in the way of what the user compares.
      expect(_strip, findsNothing);
      await tapOn(tester, key('verify.same'));
      core.securityApi.verifications.single.confirmOnOther();
      await settle(tester);
      await tapOn(tester, key('verify.done'));
      expect(find.byType(VerificationRequestPage), findsNothing);
      expect(find.byType(NewPhonePage), findsNothing);
      expect(_strip, findsOneWidget);
    });

    testWidgets('leads on when it is not them', (tester) async {
      final core = _core();
      await _start(tester, core);
      core.securityApi.verificationRequested(_request);
      await settle(tester);
      await tapOn(tester, _asked);
      await tapOn(tester, key('request.notMe'));
      expect(find.byType(NewPhonePage), findsOneWidget);
      expect(_strip, findsNothing);
      await goBack(tester);
      expect(_strip, findsOneWidget);
    });

    testWidgets('says so above the page about it, too', (tester) async {
      final core = _core();
      await _start(tester, core);
      await tapOn(tester, _strip);
      core.securityApi.verificationRequested(_request);
      await settle(tester);
      await tapOn(tester, _asked);
      await tapOn(tester, key('request.notMe'));
      // It is the page from before.
      expect(find.byType(NewPhonePage), findsOneWidget);
      await goBack(tester);
      expect(find.byType(NewPhonePage), findsNothing);
      expect(_strip, findsOneWidget);
    });

    testWidgets('asks who it is that does not take the account over', (
      tester,
    ) async {
      final core = _core()..phone.showNewPhone(null);
      core.securityApi.verificationRequested(_request);
      await _start(tester, core);
      await tapOn(tester, _asked);
      await tapOn(tester, key('request.notMe'));
      expect(find.byType(DevicesPage), findsOneWidget);
      expect(_asked, findsNothing);
    });

    testWidgets('makes room again when it gives up', (tester) async {
      final core = _core();
      core.securityApi.verificationRequested(_request);
      await _start(tester, core);
      expect(_asked, findsOneWidget);
      core.securityApi.verificationWithdrawn('request');
      await settle(tester);
      expect(_asked, findsNothing);
      expect(_strip, findsOneWidget);
    });
  });

  testWidgets('leaves the page as it is when it comes and goes', (
    tester,
  ) async {
    final core = _core();
    core.phone.showNewPhone(null);
    await _start(tester, core, home: const Scaffold(body: TextField()));
    await tester.enterText(find.byType(TextField), '写到一半');
    final focus = FocusManager.instance.primaryFocus;

    core.phone.showNewPhone(_other);
    await settle(tester);
    expect(_strip, findsOneWidget);
    expect(find.text('写到一半'), findsOneWidget);
    expect(FocusManager.instance.primaryFocus, same(focus));

    core.phone.showNewPhone(null);
    await settle(tester);
    expect(find.text('写到一半'), findsOneWidget);
    expect(FocusManager.instance.primaryFocus, same(focus));
  });

  testWidgets('makes way for the keyboard on a phone that lies', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(568, 320);
    addTearDown(tester.view.reset);
    await _start(tester, _core(), home: const Scaffold(body: TextField()));
    expect(_strip, findsOneWidget);
    await tester.enterText(find.byType(TextField), '写到一半');
    final focus = FocusManager.instance.primaryFocus;

    tester.view.viewInsets = const FakeViewPadding(bottom: 180);
    await settle(tester);
    expect(_strip, findsNothing);
    expect(FocusManager.instance.primaryFocus, same(focus));

    tester.view.viewInsets = FakeViewPadding.zero;
    await settle(tester);
    expect(_strip, findsOneWidget);
    expect(find.text('写到一半'), findsOneWidget);
    expect(FocusManager.instance.primaryFocus, same(focus));
  });

  testWidgets('keeps the top of the screen free for the system', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..padding = const FakeViewPadding(top: 40, bottom: 20);
    addTearDown(tester.view.reset);
    late EdgeInsets padding;
    final page = Builder(
      builder: (context) {
        padding = MediaQuery.paddingOf(context);
        return const SizedBox.expand();
      },
    );
    for (final (mode, icons) in [
      (ThemeMode.light, Brightness.dark),
      (ThemeMode.dark, Brightness.light),
    ]) {
      final core = _core();
      await _start(tester, core, home: page, mode: mode);
      expect(tester.getTopLeft(_strip).dy, 40);
      // The strip has taken it already.
      expect(padding, const EdgeInsets.only(bottom: 20));
      expect(SystemChrome.latestStyle!.statusBarIconBrightness, icons);

      core.phone.showNewPhone(null);
      await settle(tester);
      expect(padding, const EdgeInsets.only(top: 40, bottom: 20));
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets('is behind the app lock like everything else', (tester) async {
    final core = _core();
    await core.settingsApi.setAppLock(value: true);
    final system = FakeSystem(core)..owner = OwnerCheck.closed;
    await _start(tester, core, system: system);
    expect(_strip, findsNothing);
    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('locked.unlock'));
    expect(_strip, findsOneWidget);
  });
}
