// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/scan/code_scanner.dart';
import 'package:usir_app/shell/code_camera.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

/// A page with a [CodeScanner], and what that gave.
class _Page extends StatefulWidget {
  const _Page({super.key});

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  final List<String> codes = [];
  bool _active = true;

  void setActive({required bool active}) => setState(() => _active = active);

  @override
  Widget build(BuildContext context) => Scaffold(
    body: CodeScanner(active: _active, onCode: codes.add),
  );
}

Future<(_PageState, FakeSystem)> _show(
  WidgetTester tester, {
  CameraState camera = CameraState.running,
}) async {
  final page = GlobalKey<_PageState>();
  final system = FakeSystem()..camera = camera;
  await tester.pumpWidget(
    SystemScope(
      system: system,
      child: UsirFrame(
        locale: const Locale('zh'),
        home: _Page(key: page),
      ),
    ),
  );
  await settle(tester);
  return (page.currentState!, system);
}

void main() {
  testWidgets('gives a code once while it stays in the picture', (
    tester,
  ) async {
    final (page, system) = await _show(tester);
    // The camera sees it in one picture after the other.
    for (var i = 0; i < 10; i++) {
      system.showCode('one');
      await tester.pump(const Duration(milliseconds: 500));
    }
    expect(page.codes, ['one']);

    system.showCode('two');
    expect(page.codes, ['one', 'two']);

    // Out of the picture and back.
    await tester.pump(CodeScanner.rest);
    system.showCode('two');
    expect(page.codes, ['one', 'two', 'two']);
  });

  testWidgets('takes a break while the page works on a code', (tester) async {
    final (page, system) = await _show(tester);
    system.showCode('one');
    page.setActive(active: false);
    await tester.pump();
    expect(system.openedCamera!.paused, isTrue);
    system.showCode('two');
    await tester.pump(CodeScanner.rest);
    expect(page.codes, ['one']);

    // The same code is still there: the user gets a moment to point the phone
    // somewhere else, and need not move to try once more.
    page.setActive(active: true);
    await tester.pump();
    expect(system.openedCamera!.paused, isFalse);
    system.showCode('one');
    await tester.pump(const Duration(seconds: 1));
    system.showCode('one');
    expect(page.codes, ['one']);
    await tester.pump(const Duration(seconds: 1));
    system.showCode('one');
    expect(page.codes, ['one', 'one']);
  });

  testWidgets('takes a break under a dialog, and turns off under a page', (
    tester,
  ) async {
    final (page, system) = await _show(tester);
    final camera = system.openedCamera!;

    final dialog = tell(page.context, title: 'dialog');
    await settle(tester);
    expect(camera.paused, isTrue);
    system.showCode('one');
    expect(page.codes, isEmpty);
    await tapOn(tester, key('dialog.ok'));
    await dialog;
    expect(camera.paused, isFalse);
    expect(system.openedCamera, same(camera));

    final navigator = Navigator.of(page.context)
      ..push(MaterialPageRoute<void>(builder: (context) => const Scaffold()));
    await settle(tester);
    expect(system.openedCamera, isNull);
    navigator.pop();
    await settle(tester);
    expect(system.openedCamera, isNotNull);
    system.showCode('one');
    expect(page.codes, ['one']);

    await tester.pumpWidget(const SizedBox.shrink());
    expect(system.openedCamera, isNull);
  });

  testWidgets('gives a code again after the page that it opened', (
    tester,
  ) async {
    final (page, system) = await _show(tester);
    system.showCode('one');
    page.setActive(active: false);
    final navigator = Navigator.of(page.context)
      ..push(MaterialPageRoute<void>(builder: (context) => const Scaffold()));
    await settle(tester);

    navigator.pop();
    page.setActive(active: true);
    await tester.pump();
    // The phone still points at it. As after a break, that is given again,
    // but not at once.
    for (var i = 0; i < 4; i++) {
      system.showCode('one');
      await tester.pump(CodeScanner.rest ~/ 4);
    }
    expect(page.codes, ['one']);
    system.showCode('one');
    expect(page.codes, ['one', 'one']);
  });

  testWidgets('says when the user does not allow the camera', (tester) async {
    final (page, system) = await _show(tester, camera: CameraState.notAllowed);
    expect(find.text('U社 还不能使用相机'), findsOneWidget);
    await tapOn(tester, key('scan.settings'));
    expect(system.appSettingsOpened, 1);
    expect(find.byType(SnackBar), findsNothing);

    // They allowed it there, and came back.
    system.camera = CameraState.running;
    await settle(tester);
    expect(find.text('U社 还不能使用相机'), findsNothing);
    system.showCode('one');
    expect(page.codes, ['one']);
  });

  testWidgets('says where to look when the settings do not open', (
    tester,
  ) async {
    final (_, system) = await _show(tester, camera: CameraState.notAllowed);
    system.hasAppSettings = false;
    await tapOn(tester, key('scan.settings'));
    expect(find.textContaining('请自己到设置里找到 U社'), findsOneWidget);
  });

  testWidgets('opens the camera anew when it did not start', (tester) async {
    final (page, system) = await _show(tester, camera: CameraState.busy);
    final camera = system.openedCamera;
    expect(find.text('相机打不开'), findsOneWidget);

    await tapOn(tester, key('scan.retry'));
    expect(system.openedCamera, isNot(same(camera)));
    expect(find.text('相机打不开'), findsOneWidget);

    system.camera = CameraState.running;
    await tapOn(tester, key('scan.retry'));
    system.showCode('one');
    expect(page.codes, ['one']);
  });

  testWidgets('a phone without a camera', (tester) async {
    await tester.pumpWidget(
      SystemScope(
        system: const NoSystemServices(),
        child: UsirFrame(
          locale: const Locale('zh'),
          home: Scaffold(body: CodeScanner(onCode: (_) {})),
        ),
      ),
    );
    await settle(tester);
    expect(find.text('这台手机没有能用的相机'), findsOneWidget);
  });

  testWidgets('scrolls together with the texts when they are large', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = smallPhone;
    tester.platformDispatcher.textScaleFactorTestValue = largeText;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);

    for (final camera in [CameraState.running, CameraState.notAllowed]) {
      await tester.pumpWidget(
        SystemScope(
          key: ValueKey(camera),
          system: FakeSystem()..camera = camera,
          child: UsirFrame(
            locale: const Locale('zh'),
            home: Scaffold(
              body: ScannerBody(
                scanner: CodeScanner(onCode: (_) {}),
                below: const Column(
                  children: [
                    SizedBox(height: 600),
                    Text('last', key: Key('last')),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      await settle(tester);
      expect(key('last').hitTestable(), findsNothing, reason: camera.name);

      // On the picture, or on why there is none.
      await tester.dragFrom(const Offset(160, 160), const Offset(0, -3000));
      await settle(tester);
      expect(key('last').hitTestable(), findsOneWidget, reason: camera.name);
    }
  });

  testWidgets('waits until the page before has let go of the camera', (
    tester,
  ) async {
    final (page, system) = await _show(tester);
    final camera = system.openedCamera;
    expect(camera, isNotNull);

    final above = GlobalKey<_PageState>();
    final pages = Navigator.of(page.context);
    unawaited(
      pages.push(MaterialPageRoute<void>(builder: (_) => _Page(key: above))),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    // Both are to be seen while one slides over the other.
    expect(above.currentState, isNotNull);
    expect(system.openedCamera, same(camera));
    await settle(tester);
    system.showCode('one');
    expect(page.codes, isEmpty);
    expect(above.currentState!.codes, ['one']);

    pages.pop();
    await settle(tester);
    system.showCode('two');
    expect(page.codes, ['two']);
  });

  testWidgets('keeps the camera when the user turns the phone', (tester) async {
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = phone;
    // Large on the narrow side, and not on the wide one: the picture goes to
    // another place.
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    final system = FakeSystem();
    final codes = <String>[];
    await tester.pumpWidget(
      SystemScope(
        system: system,
        child: UsirFrame(
          locale: const Locale('zh'),
          home: Scaffold(
            body: ScannerBody(
              scanner: CodeScanner(onCode: codes.add),
              below: const Text('below'),
            ),
          ),
        ),
      ),
    );
    await settle(tester);
    final camera = system.openedCamera;
    expect(camera, isNotNull);

    for (final (code, size) in [('one', phone.flipped), ('two', phone)]) {
      tester.view.physicalSize = size;
      await settle(tester);
      expect(system.openedCamera, same(camera));
      system.showCode(code);
      expect(codes.last, code);
    }
  });
}
