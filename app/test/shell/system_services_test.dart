// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/shell/system_services.dart';

import '../support/fake_system.dart';

/// The app showing [pages], each on a secret screen on top of the one
/// before.
Widget _app(FakeSystem system, List<String> pages) => _show(system, [
  for (final page in pages)
    SecretScreen(key: ValueKey(page), child: Text(page)),
]);

Widget _show(FakeSystem system, List<Widget> pages) => SystemScope(
  system: system,
  child: MaterialApp(home: Stack(children: pages)),
);

void main() {
  testWidgets('a secret shows only once the screen is hidden', (tester) async {
    final system = FakeSystem()..holdHide = Completer();
    await tester.pumpWidget(_app(system, ['words']));
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('words'), findsNothing);

    system.holdHide!.complete();
    await tester.pump();
    await tester.pump();
    expect(system.screenHidden, isTrue);
    expect(find.text('words'), findsOneWidget);
  });

  testWidgets('the screen stays hidden until the last secret is gone', (
    tester,
  ) async {
    final system = FakeSystem();
    await tester.pumpWidget(_app(system, ['words']));
    await tester.pumpWidget(_app(system, ['words', 'quiz']));
    await tester.pump();
    expect(find.text('quiz'), findsOneWidget);

    await tester.pumpWidget(_app(system, ['quiz']));
    await tester.pump();
    expect(system.screenHidden, isTrue);

    await tester.pumpWidget(_app(system, []));
    await tester.pump();
    expect(system.screenHidden, isFalse);
  });

  testWidgets('the screen stays on until the last long task is over', (
    tester,
  ) async {
    final system = FakeSystem();
    Future<void> show(List<String> tasks) => tester.pumpWidget(
      _show(system, [
        for (final task in tasks)
          KeepScreenOn(key: ValueKey(task), child: Text(task)),
      ]),
    );
    expect(system.screenStaysOn, isFalse);
    await show(['export']);
    expect(find.text('export'), findsOneWidget);
    expect(system.screenStaysOn, isTrue);
    await show(['export', 'move']);
    await show(['move']);
    expect(system.screenStaysOn, isTrue);
    await show([]);
    expect(system.screenStaysOn, isFalse);
  });
}
