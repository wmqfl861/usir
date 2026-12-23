// SPDX-License-Identifier: AGPL-3.0-only

// Finding and using what is on a page, as a user does.

import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import 'page_goldens.dart';

/// Finds a widget by the text of its key.
Finder key(String name) => find.byKey(Key(name));

/// Taps [target], after scrolling to it if need be, and lets the page do
/// what it does then.
Future<void> tapOn(WidgetTester tester, Finder target) async {
  await _bringIntoView(tester, target);
  await tester.tap(target);
  await settle(tester);
}

/// Goes back with the arrow in the bar.
Future<void> goBack(WidgetTester tester) =>
    tapOn(tester, find.byType(BackButton).last);

/// Types [text] into the field [target] in place of what is there.
Future<void> typeInto(WidgetTester tester, Finder target, String text) async {
  await _bringIntoView(tester, target);
  await tester.enterText(target, text);
  await settle(tester);
}

/// Leaves the app for another one.
void leaveApp(WidgetTester tester) => _goThrough(tester, const [
  AppLifecycleState.inactive,
  AppLifecycleState.hidden,
  AppLifecycleState.paused,
]);

/// Comes back to the app after [leaveApp].
Future<void> comeBack(WidgetTester tester) async {
  _goThrough(tester, const [
    AppLifecycleState.hidden,
    AppLifecycleState.inactive,
    AppLifecycleState.resumed,
  ]);
  await settle(tester);
}

void _goThrough(WidgetTester tester, List<AppLifecycleState> states) =>
    states.forEach(tester.binding.handleAppLifecycleStateChanged);

Future<void> _bringIntoView(WidgetTester tester, Finder target) async {
  if (target.hitTestable().evaluate().isNotEmpty) return;
  // A long page builds its end only once it comes near. What stands above or
  // below it may scroll too, but is not as high.
  final page = listsOnScreen(tester)
      .map((list) => list.position)
      .reduce((a, b) => b.viewportDimension > a.viewportDimension ? b : a);
  while (target.evaluate().isEmpty && page.extentAfter > 0) {
    page.jumpTo(math.min(page.pixels + 100, page.maxScrollExtent));
    await tester.pump();
  }
  await tester.ensureVisible(target);
  await tester.pump();
}

/// Whether the [UsirButton] that [target] finds takes a tap.
bool canTap(WidgetTester tester, Finder target) {
  final button = tester.widget<UsirButton>(target);
  return button.onPressed != null && !button.busy;
}
