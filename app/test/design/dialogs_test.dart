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
