// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/push.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/me/language_page.dart';
import 'package:usir_app/features/messages/person_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/security/locked_page.dart';
import 'package:usir_app/shell/app_lock.dart';
import 'package:usir_app/shell/home_tabs.dart';
import 'package:usir_app/shell/system_services.dart';

import '../features/account/pages.dart';
import '../support/fake_push.dart';
import '../support/fake_system.dart';
import '../support/page_goldens.dart';
import '../support/read_aloud.dart';
import '../support/taps.dart';

/// Starts the app with the demo data and the lock on. The user answers with
/// [owner], once [dialog] is completed if there is one.
Future<FakeSystem> _start(
  WidgetTester tester, {
  OwnerCheck owner = OwnerCheck.confirmed,
  Completer<void>? dialog,
  FakePush? push,
}) async {
  final core = demoCore(hasNews: false);
  core.pushApi.places['!hemiao'] = const NoticePlace.chat(
    chatId: 'demo-chat-hemiao',
  );
  await core.settingsApi.setAppLock(value: true);
  final system = FakeSystem(core)
    ..owner = owner
    ..ownerDialog = dialog;
  await startApp(tester, core, system: system, push: push);
  return system;
}

/// What the user sees: the lock, and nothing of the pages.
void _expectLocked() {
  expect(find.byType(LockedPage), findsOneWidget);
  expect(find.byType(HomeTabs), findsNothing);
}

void _expectOpen() {
  expect(find.byType(LockedPage), findsNothing);
  expect(find.byType(HomeTabs), findsOneWidget);
}

/// Something is in front of the app for a moment, and it stays there.
void _interrupt(WidgetTester tester) => tester.binding
  ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
  ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);

/// The phone tells the settings when the test says so.
class _SlowSettings extends MockSettingsApi {
  final known = StreamController<Settings>();

  @override
  Stream<Settings> settings() => known.stream;
}

void main() {
  setUpGoldens();

  pageGolden(
    'locked',
    opened: false,
    page: () => LockedPage(onUnlock: (_) async {}),
  );

  testWidgets('nobody sees anything before they have unlocked', (tester) async {
    final semantics = tester.ensureSemantics();
    final dialog = Completer<void>();
    final system = await _start(tester, dialog: dialog);
    _expectLocked();
    expect(system.ownerReasons, ['解锁 U社']);
    // Neither does a screen reader, which says that the app is locked.
    final name = DemoPerson.yuan.nickname!;
    expect(find.bySemanticsLabel(RegExp(name)), findsNothing);
    expect(namesOfPage(tester), ['U社 已锁定']);

    dialog.complete();
    await settle(tester);
    _expectOpen();
    expect(find.bySemanticsLabel(RegExp(name)), findsWidgets);
    semantics.dispose();
  });

  testWidgets('the user can try again after closing the dialog', (
    tester,
  ) async {
    final system = await _start(tester, owner: OwnerCheck.closed);
    _expectLocked();
    // The dialog has been in front of the app, which is no reason to ask
    // again: that would never end.
    _interrupt(tester);
    await settle(tester);
    expect(system.ownerReasons, hasLength(1));

    await tapOn(tester, key('locked.unlock'));
    expect(system.ownerReasons, hasLength(2));
    _expectLocked();
    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('locked.unlock'));
    _expectOpen();
  });

  testWidgets('asks again whenever the app comes back', (tester) async {
    final system = await _start(tester);
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.profile'));
    await tapOn(tester, key('profile.name'));
    await typeInto(tester, key('name.field'), '新名字');
    expect(tester.testTextInput.isVisible, isTrue);

    leaveApp(tester);
    // The lock is there before the app comes back.
    await tester.pump();
    expect(find.byType(LockedPage), findsOneWidget);
    expect(find.text('新名字'), findsNothing);
    expect(tester.testTextInput.isVisible, isFalse);
    expect(system.ownerReasons, hasLength(1));

    system.owner = OwnerCheck.closed;
    await comeBack(tester);
    expect(system.ownerReasons, hasLength(2));
    expect(find.byType(LockedPage), findsOneWidget);
    leaveApp(tester);
    system.owner = OwnerCheck.confirmed;
    await comeBack(tester);
    expect(system.ownerReasons, hasLength(3));
    // Everything is as the user left it.
    expect(find.byType(LockedPage), findsNothing);
    expect(find.text('新名字'), findsOneWidget);
  });

  testWidgets('something in front of the app does not lock it', (tester) async {
    final system = await _start(tester);
    _interrupt(tester);
    await settle(tester);
    _expectOpen();
    expect(system.ownerReasons, hasLength(1));
  });

  testWidgets('starts in the background without asking', (tester) async {
    leaveApp(tester);
    final system = await _start(tester);
    expect(system.ownerReasons, isEmpty);
    await comeBack(tester);
    expect(system.ownerReasons, hasLength(1));
    _expectOpen();
  });

  testWidgets('shows nothing before it knows whether it is on', (tester) async {
    final settings = _SlowSettings();
    final core = MockUsirApp(phone: MockPhone.regular(), settings: settings);
    final system = FakeSystem(core);
    await startApp(tester, core, system: system);
    expect(find.byType(LockedPage), findsNothing);
    expect(find.byType(HomeTabs), findsNothing);
    settings.known.add(MockSettingsApi.defaults);
    await settle(tester);
    _expectOpen();
    expect(system.ownerReasons, isEmpty);
  });

  testWidgets('a phone without the lock never asks', (tester) async {
    final core = demoCore(hasNews: false);
    final system = FakeSystem(core);
    await startApp(tester, core, system: system);
    _expectOpen();
    expect(system.hiddenInRecentApps, isFalse);
    leaveApp(tester);
    await comeBack(tester);
    _expectOpen();
    expect(system.ownerReasons, isEmpty);

    // Whoever turns it on is not locked out at once.
    final context = tester.element(find.byType(HomeTabs));
    expect(
      await AppLock.ask(context, reason: '打开 App 锁'),
      OwnerCheck.confirmed,
    );
    await core.settingsApi.setAppLock(value: true);
    await settle(tester);
    _expectOpen();
    expect(system.hiddenInRecentApps, isTrue);
    await core.settingsApi.setAppLock(value: false);
    await settle(tester);
    expect(system.hiddenInRecentApps, isFalse);
  });

  testWidgets('a phone without a screen lock lets everybody in and says so', (
    tester,
  ) async {
    await _start(tester, owner: OwnerCheck.noScreenLock);
    _expectOpen();
    expect(find.text('这台手机没有设锁屏密码，App 锁现在不起作用。'), findsOneWidget);
  });

  group('when the dialog takes the app to the background', () {
    testWidgets('the lock opens', (tester) async {
      final dialog = Completer<void>();
      final system = await _start(tester, dialog: dialog);
      leaveApp(tester);
      dialog.complete();
      await comeBack(tester);
      _expectOpen();
      expect(system.ownerReasons, hasLength(1));
    });

    testWidgets('the lock does not ask again and again', (tester) async {
      final dialog = Completer<void>();
      final system = await _start(
        tester,
        owner: OwnerCheck.closed,
        dialog: dialog,
      );
      leaveApp(tester);
      dialog.complete();
      await comeBack(tester);
      _expectLocked();
      expect(system.ownerReasons, hasLength(1));
    });

    /// A page asks whether this phone is the user's, and the app is in the
    /// background meanwhile.
    Future<FakeSystem> askOnPage(WidgetTester tester) async {
      final system = await _start(tester);
      system.ownerDialog = Completer();
      final context = tester.element(find.byType(HomeTabs));
      unawaited(confirmOwner(context, reason: '更换密钥'));
      await settle(tester);
      expect(system.ownerReasons.last, '更换密钥');
      leaveApp(tester);
      return system;
    }

    testWidgets('a page goes on', (tester) async {
      final system = await askOnPage(tester);
      system.ownerDialog!.complete();
      await comeBack(tester);
      _expectOpen();
      expect(system.ownerReasons, hasLength(2));
    });

    testWidgets('a page is locked when the user has left', (tester) async {
      final system = await askOnPage(tester);
      system.owner = OwnerCheck.closed;
      system.ownerDialog!.complete();
      await comeBack(tester);
      _expectLocked();
    });

    testWidgets('a page is locked until the phone says how it went', (
      tester,
    ) async {
      final system = await askOnPage(tester);
      await comeBack(tester);
      _expectLocked();
      system.ownerDialog!.complete();
      await settle(tester);
      _expectOpen();
    });
  });

  testWidgets('going back leaves the app and closes no page', (tester) async {
    final calls = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        calls.add('${call.method} ${call.arguments}');
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    final system = await _start(tester);
    // Flutter tells the phone only once it knows that the app is in front.
    _interrupt(tester);
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.language'));
    const handlesBack = 'SystemNavigator.setFrameworkHandlesBack';
    bool isAboutBack(String call) => call.startsWith(handlesBack);
    expect(calls.lastWhere(isAboutBack), '$handlesBack true');

    leaveApp(tester);
    system.owner = OwnerCheck.closed;
    await comeBack(tester);
    expect(calls.lastWhere(isAboutBack), '$handlesBack false');
    expect(calls, isNot(contains(startsWith('SystemNavigator.pop'))));
    await tester.binding.handlePopRoute();
    expect(calls, contains(startsWith('SystemNavigator.pop')));

    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('locked.unlock'));
    expect(find.byType(LanguagePage), findsOneWidget);
    expect(calls.lastWhere(isAboutBack), '$handlesBack true');
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.byType(LanguagePage), findsNothing);
  });

  testWidgets('a dialog is behind it, too', (tester) async {
    final system = await _start(tester);
    system.openLink('usir://u#broken');
    await settle(tester);
    expect(find.byType(AlertDialog), findsOneWidget);
    leaveApp(tester);
    system.owner = OwnerCheck.closed;
    await comeBack(tester);
    expect(find.byType(LockedPage), findsOneWidget);
    expect(find.byType(AlertDialog), findsNothing);
    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('locked.unlock'));
    expect(find.byType(AlertDialog), findsOneWidget);
  });

  testWidgets('a link that opens the app waits behind it', (tester) async {
    final system = await _start(tester, owner: OwnerCheck.closed);
    system.openLink(demoUserLink(DemoPerson.values[1]));
    await settle(tester);
    _expectLocked();
    expect(find.byType(PersonPage), findsNothing);
    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('locked.unlock'));
    expect(find.byType(PersonPage), findsOneWidget);
  });

  testWidgets('the chat of a notice waits behind it', (tester) async {
    final push = FakePush();
    final system = await _start(tester, owner: OwnerCheck.closed, push: push);
    push.tapNotice('!hemiao');
    await settle(tester);
    _expectLocked();
    expect(find.byType(PrivateChatPage), findsNothing);
    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('locked.unlock'));
    expect(find.byType(PrivateChatPage), findsOneWidget);
  });

  testWidgets('the camera is off behind it', (tester) async {
    final system = await _start(tester);
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.code'));
    await tapOn(tester, key('code.scan'));
    expect(system.openedCamera, isNotNull);
    leaveApp(tester);
    system.owner = OwnerCheck.closed;
    await comeBack(tester);
    expect(system.openedCamera, isNull);
    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('locked.unlock'));
    expect(system.openedCamera, isNotNull);
  });
}
