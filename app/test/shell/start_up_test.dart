// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/messages/chat_row.dart';
import 'package:usir_app/features/security/locked_page.dart';
import 'package:usir_app/platform/updates.dart';
import 'package:usir_app/shell/phone_notices.dart';
import 'package:usir_app/shell/session_gate.dart';
import 'package:usir_app/shell/start_up.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/updates_scope.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/fake_push.dart';
import '../support/fake_system.dart';
import '../support/fake_updates.dart';
import '../support/page_goldens.dart';

const _tooNew = UsirError(
  kind: ErrorKind.unsupported,
  code: CoreErrorCodes.archiveTooNew,
  message: 'the archive is newer than the app',
);

void main() {
  setUpGoldens();

  pageGolden(
    'start_up_error',
    opened: false,
    page: () => StartUpErrorPage(error: _tooNew, onRetry: () {}),
  );

  testWidgets('waits for the core library, then shows the app', (tester) async {
    final opening = Completer<UsirApp>();
    await tester.pumpWidget(StartUp(open: () => opening.future));
    expect(find.byType(CircularProgressIndicator), findsNothing);
    await tester.pump(PageLoading.delay);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);

    opening.complete(MockUsirApp());
    await tester.pumpAndSettle();
    expect(find.byType(SessionGate), findsOneWidget);
  });

  group('the start screen of the phone', () {
    /// Whether the phone shows what the app has drawn.
    bool isGone(WidgetTester tester) => tester.binding.sendFramesToEngine;

    /// Lets [app] start until the user sees something of it.
    Future<void> start(WidgetTester tester, Widget app) async {
      await tester.pumpWidget(app);
      expect(isGone(tester), isFalse);
      // The core library takes its time.
      await tester.pump(const Duration(seconds: 1));
      for (var frames = 0; !isGone(tester); frames++) {
        expect(frames, lessThan(5));
        await tester.pump();
      }
    }

    Widget onCore(UsirApp core) => StartUp(
      open: () => Future.delayed(const Duration(seconds: 1), () => core),
    );

    testWidgets('stays until the chats are there', (tester) async {
      await start(tester, onCore(demoCore(hasNews: false)));
      expect(find.byType(ChatRow), findsWidgets);
    });

    testWidgets('stays until the way in is there', (tester) async {
      await start(tester, onCore(MockUsirApp(phone: MockPhone())));
      expect(find.byType(WelcomePage), findsOneWidget);
    });

    testWidgets('makes room for the lock', (tester) async {
      final core = demoCore();
      await core.settingsApi.setAppLock(value: true);
      final system = FakeSystem(core)..owner = OwnerCheck.closed;
      await start(tester, UsirShell(core: core, system: system));
      expect(find.byType(LockedPage), findsOneWidget);
    });

    testWidgets('makes room for what went wrong', (tester) async {
      await tester.pumpWidget(StartUp(open: () async => throw _tooNew));
      await tester.pump();
      expect(isGone(tester), isTrue);
      expect(find.byType(StartUpErrorPage), findsOneWidget);
    });

    testWidgets('does not stay for ever', (tester) async {
      await tester.pumpWidget(StartUp(open: () => Completer<UsirApp>().future));
      await tester.pump(
        KeepStartScreen.limit - const Duration(milliseconds: 1),
      );
      expect(isGone(tester), isFalse);
      await tester.pump(const Duration(milliseconds: 1));
      expect(isGone(tester), isTrue);
      expect(find.byType(CircularProgressIndicator), findsOneWidget);
    });
  });

  testWidgets('uses the whole screen from the start', (tester) async {
    final asked = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        asked.add(call.method);
        return null;
      },
    );
    await tester.pumpWidget(StartUp(open: () => Completer<UsirApp>().future));
    expect(asked, contains('SystemChrome.setEnabledSystemUIMode'));
  });

  testWidgets('says why it does not start, and tries again', (tester) async {
    var tries = 0;
    await tester.pumpWidget(
      StartUp(open: () async => ++tries == 1 ? throw _tooNew : MockUsirApp()),
    );
    await tester.pumpAndSettle();
    expect(find.byType(SessionGate), findsNothing);
    final context = tester.element(find.byType(PageError));
    expect(find.text(errorText(context, _tooNew)), findsOneWidget);

    await tester.tap(find.byKey(const Key('page.retry')));
    await tester.pumpAndSettle();
    expect(tries, 2);
    expect(find.byType(SessionGate), findsOneWidget);
  });

  testWidgets('has the user hear of new messages once the core library is '
      'open', (tester) async {
    final cores = <UsirApp>[];
    final push = FakePush();
    final opened = MockUsirApp();
    var tries = 0;
    await tester.pumpWidget(
      StartUp(
        open: () async => ++tries == 1 ? throw _tooNew : opened,
        push: (core) {
          cores.add(core);
          return push;
        },
      ),
    );
    await tester.pumpAndSettle();
    expect(cores, isEmpty);
    await tester.tap(find.byKey(const Key('page.retry')));
    await tester.pumpAndSettle();
    expect(cores, [same(opened)]);
    final gate = tester.element(find.byType(SessionGate));
    expect(PhoneNotices.pushOf(gate), same(push));
  });

  testWidgets('looks for a newer version once the core library is open, and '
      'does not wait for it', (tester) async {
    final updates = FakeUpdates();
    final started = Completer<AppUpdates>();
    final opened = MockUsirApp();
    final cores = <UsirApp>[];
    var tries = 0;
    await tester.pumpWidget(
      StartUp(
        open: () async => ++tries == 1 ? throw _tooNew : opened,
        updates: (core) {
          cores.add(core);
          return started.future;
        },
      ),
    );
    await tester.pumpAndSettle();
    expect(cores, isEmpty);
    await tester.tap(find.byKey(const Key('page.retry')));
    await tester.pumpAndSettle();
    expect(cores, [same(opened)]);
    AppUpdates? known() =>
        UpdatesScope.of(tester.element(find.byType(SessionGate)));
    expect(known(), isNull);
    started.complete(updates);
    await tester.pumpAndSettle();
    expect(known(), same(updates));
  });

  testWidgets('an archive that is only out of reach for now', (tester) async {
    for (final error in const [
      MockErrors.archiveBusy,
      MockErrors.storageFull,
    ]) {
      var tries = 0;
      await tester.pumpWidget(
        StartUp(
          key: ValueKey(error.code),
          open: () async => ++tries == 1 ? throw error : MockUsirApp(),
        ),
      );
      await tester.pumpAndSettle();
      final context = tester.element(find.byType(PageError));
      expect(find.text(errorText(context, error)), findsOneWidget);
      // All that the page offers is to try again.
      expect(find.byType(UsirButton), findsOneWidget);
      await tester.tap(find.byKey(const Key('page.retry')));
      await tester.pumpAndSettle();
      expect(find.byType(SessionGate), findsOneWidget);
    }
  });

  testWidgets('a library that does not load is no blank screen', (
    tester,
  ) async {
    await tester.pumpWidget(
      StartUp(open: () async => throw ArgumentError('no library')),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isArgumentError);
    expect(find.byKey(const Key('page.retry')), findsOneWidget);
  });
}
