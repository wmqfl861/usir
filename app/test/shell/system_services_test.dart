// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/shell/system_services.dart';

import '../support/fake_system.dart';

/// The app showing [pages], each on a secret screen on top of the one
/// before.
Widget _app(FakeSystem system, List<String> pages) => SystemScope(
  system: system,
  child: MaterialApp(
    home: Stack(
      children: [
        for (final page in pages)
          SecretScreen(key: ValueKey(page), child: Text(page)),
      ],
    ),
  ),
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
}
