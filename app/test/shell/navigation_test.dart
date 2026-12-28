// SPDX-License-Identifier: AGPL-3.0-only

// What a page closes with.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/shell/navigation.dart';

void main() {
  /// A page that is through with what it was opened for once [isDone].
  Widget page({required bool isDone}) {
    final page = Scaffold(appBar: AppBar(), body: const Text('page'));
    return isDone ? PageResult(result: true, child: page) : page;
  }

  /// Opens [page] above another one, and gives what it closes with once the
  /// user has done [leave].
  Future<bool?> closedWith(
    WidgetTester tester,
    Widget page,
    Future<void> Function() leave,
  ) async {
    await tester.pumpWidget(
      MaterialApp(key: UniqueKey(), home: const Scaffold()),
    );
    final result = openPage<bool>(tester.element(find.byType(Scaffold)), page);
    await tester.pumpAndSettle();
    await leave();
    await tester.pumpAndSettle();
    expect(find.text('page'), findsNothing);
    return result;
  }

  testWidgets('a page that is through says so whichever way it is left', (
    tester,
  ) async {
    for (final leave in <Future<void> Function()>[
      () => tester.tap(find.byType(BackButton)),
      tester.binding.handlePopRoute,
      () async => backToTabs(tester.element(find.text('page'))),
      () async => closePage<bool>(tester.element(find.text('page'))),
      () async => closePageOf<bool>(tester.element(find.text('page'))),
    ]) {
      expect(await closedWith(tester, page(isDone: true), leave), isTrue);
      expect(await closedWith(tester, page(isDone: false), leave), isNull);
    }
  });

  testWidgets('an answer goes before that', (tester) async {
    final result = await closedWith(
      tester,
      page(isDone: true),
      () async => closePage(tester.element(find.text('page')), false),
    );
    expect(result, isFalse);
  });

  testWidgets('nobody waits for an answer', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: Scaffold()));
    final below = tester.element(find.byType(Scaffold));
    openPage<void>(below, page(isDone: true)).ignore();
    await tester.pumpAndSettle();
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(find.text('page'), findsNothing);
  });
}
