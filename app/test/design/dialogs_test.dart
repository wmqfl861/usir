// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/in_app.dart';

void main() {
  /// Opens a dialog with [open] and gives what comes out of it once [act] is
  /// through.
  Future<T> answer<T>(
    WidgetTester tester,
    Future<T> Function(BuildContext context) open,
    Future<void> Function() act,
  ) async {
    final result = await withAppContext(tester, open);
    await tester.pumpAndSettle();
    await act();
    await tester.pumpAndSettle();
    return result;
  }

  testWidgets('confirm is true only for the button that says so', (
    tester,
  ) async {
    Future<bool> ask(Future<void> Function() act) => answer(
      tester,
      (context) => confirm(context, title: '删除？', confirmLabel: '删除'),
      act,
    );
    expect(
      await ask(() => tester.tap(find.byKey(const Key('dialog.confirm')))),
      isTrue,
    );
    expect(await ask(() => tester.tap(find.text('取消'))), isFalse);
    // Beside the dialog.
    expect(await ask(() => tester.tapAt(const Offset(5, 5))), isFalse);
  });

  testWidgets('says what it asks where only a few lines fit', (tester) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(568, 320);
    tester.platformDispatcher.textScaleFactorTestValue = 3;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    const title = 'Send them a reminder?';
    const text = 'They see that you are waiting for them.';
    final asked = answer(
      tester,
      (context) => confirm(
        context,
        title: title,
        text: text,
        confirmLabel: 'Send the reminder',
      ),
      () async {
        final screen = Offset.zero & tester.view.physicalSize;
        expect(screen.contains(tester.getCenter(find.text(title))), isTrue);
        final button = find.byKey(const Key('dialog.confirm'));
        await tester.ensureVisible(button);
        await tester.pumpAndSettle();
        await tester.tap(button);
      },
    );
    expect(await asked, isTrue);
  });

  testWidgets('fits also while a keyboard comes and goes', (tester) async {
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    tester.view.devicePixelRatio = 1;
    for (final (height, factor) in [
      (320.0, 1.0),
      (360.0, 1.0),
      (360.0, 1.3),
      (360.0, 2.0),
      (412.0, 1.0),
      (412.0, 2.0),
      (412.0, 3.0),
    ]) {
      tester.view.physicalSize = Size(2 * height, height);
      tester.platformDispatcher.textScaleFactorTestValue = factor;
      await answer(
        tester,
        (context) => confirm(
          context,
          title: 'Send them a reminder?',
          text: 'They see that you are waiting for them.',
          confirmLabel: 'Send the reminder',
        ),
        () async {
          final keyboard = [for (var h = 0.0; h <= 0.6 * height; h += 12) h];
          for (final h in [...keyboard, ...keyboard.reversed]) {
            tester.view.viewInsets = FakeViewPadding(bottom: h);
            await tester.pump(const Duration(milliseconds: 16));
            expect(
              tester.takeException(),
              isNull,
              reason: '$height high, text $factor, keyboard $h',
            );
          }
          // In the largest text the buttons are at the end of the text.
          await tester.ensureVisible(find.text('取消'));
          await tester.pumpAndSettle();
          await tester.tap(find.text('取消'));
        },
      );
    }
  });

  testWidgets('choose gives the choice, or null', (tester) async {
    Future<int?> ask(Future<void> Function() act) => answer(
      tester,
      (context) => choose(
        context,
        choices: const [
          Choice(value: 1, label: 'one'),
          Choice(value: 2, label: 'two'),
        ],
      ),
      act,
    );
    expect(await ask(() => tester.tap(find.text('two'))), 2);
    expect(await ask(() => tester.tapAt(const Offset(5, 5))), isNull);
  });
}
