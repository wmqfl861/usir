// SPDX-License-Identifier: AGPL-3.0-only

// Helpers that the tests against the mock core and against the real core
// library share.

import 'dart:io';
import 'dart:math';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/frb_generated.dart';

/// Pumps frames until [finder] finds something. `testWidgets` runs on a
/// fake clock, on which the futures and streams of the real core library
/// never complete; this lets real time pass between the frames, so the
/// same scenario runs against both cores.
Future<void> pumpUntilFound(
  WidgetTester tester,
  Finder finder, {
  int attempts = 500,
}) async {
  if (await _comes(tester, finder, attempts: attempts)) return;
  _failFor(tester, finder);
}

/// Pumps frames until [finder] finds nothing any more. The core library tells
/// each widget of a change on its own, so what goes with it may still be there
/// for a frame when what comes with it is on the screen.
Future<void> pumpUntilGone(WidgetTester tester, Finder finder) async {
  if (await _until(tester, () => finder.evaluate().isEmpty)) return;
  expect(finder, findsNothing);
}

Future<bool> _comes(
  WidgetTester tester,
  Finder finder, {
  required int attempts,
}) => _until(tester, () => finder.evaluate().isNotEmpty, attempts: attempts);

Future<bool> _until(
  WidgetTester tester,
  bool Function() isSo, {
  int attempts = 500,
}) async {
  for (var i = 0; i < attempts; i++) {
    await tester.pump();
    if (isSo()) return true;
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 20)),
    );
  }
  return false;
}

Never _failFor(WidgetTester tester, Finder finder) {
  final texts = [
    for (final text in tester.widgetList<RichText>(find.byType(RichText)))
      text.text.toPlainText(),
  ];
  fail('nothing found for $finder; on the screen: ${texts.join(' | ')}');
}

/// Taps what [finder] finds once it is there and its page has come to its
/// place, after scrolling to it if need be.
Future<void> tapWhenFound(WidgetTester tester, Finder finder) async {
  await bringIntoView(tester, finder);
  // A short message at the bottom of the screen lies over it for a moment.
  for (var i = 0; i < 20 && finder.hitTestable().evaluate().isEmpty; i++) {
    await tester.pump(const Duration(milliseconds: 500));
  }
  await tester.tap(finder);
}

/// Taps [button] until that brings what [finder] finds: a real server sends
/// one code a minute to an address, and has the user wait for the next.
Future<void> tapUntilFound(
  WidgetTester tester,
  Finder button,
  Finder finder,
) async {
  for (var i = 0; i < 40; i++) {
    await tapWhenFound(tester, button);
    if (await _comes(tester, finder, attempts: 100)) return;
  }
  _failFor(tester, finder);
}

/// Waits for what [finder] finds, wherever it is on the page, and scrolls to
/// it if need be.
Future<void> bringIntoView(WidgetTester tester, Finder finder) async {
  // Soon for the first time, and less and less often while a server is slow.
  for (var i = 0; !await _comes(tester, finder, attempts: 25 << i); i++) {
    if (i == 4) _failFor(tester, finder);
    await _lookFurtherDown(tester, finder);
  }
  // The keyboard of a slow phone comes up late and makes the page shorter,
  // which builds only what is near. It may come after the page was scrolled.
  do {
    await tester.pumpAndSettle();
    if (finder.evaluate().isEmpty) await scrollTo(tester, finder);
    await tester.ensureVisible(finder);
    await tester.pumpAndSettle();
  } while (finder.evaluate().isEmpty);
}

/// Scrolls down to what [finder] finds, if the page has it: it builds only
/// what is near, and the keyboard of a phone leaves little of it on the
/// screen. Otherwise the page stays where it is.
Future<void> _lookFurtherDown(WidgetTester tester, Finder finder) async {
  // It may still be coming in over the one before.
  await tester.pump(const Duration(seconds: 1));
  await tester.pump();
  final pages = find.byType(Scrollable);
  if (pages.evaluate().isEmpty) return;
  final page = tester.state<ScrollableState>(pages.first);
  // The latest message of a conversation is at the end already.
  if (page.axisDirection != AxisDirection.down) return;
  final position = page.position;
  final start = position.pixels;
  for (var i = 0; i < 50 && position.extentAfter > 0; i++) {
    position.jumpTo(position.pixels + min(200, position.extentAfter));
    await tester.pump();
    if (!page.mounted || finder.evaluate().isNotEmpty) return;
  }
  position.jumpTo(start);
  await tester.pump();
}

/// Scrolls the page to what [finder] finds, once the page has come to its
/// place, beginning at its top: a long one builds only what is near.
Future<void> scrollTo(WidgetTester tester, Finder finder) async {
  await tester.pumpAndSettle();
  final page = find.byType(Scrollable).first;
  tester.state<ScrollableState>(page).position.jumpTo(0);
  await tester.pump();
  try {
    await tester.scrollUntilVisible(finder, 200, scrollable: page);
  } on StateError {
    if (finder.evaluate().isEmpty) _failFor(tester, finder);
    rethrow;
  }
}

/// Types [text] into the field that [finder] finds, once it is there and its
/// page has come to its place, after scrolling to it if need be.
Future<void> typeWhenFound(
  WidgetTester tester,
  Finder finder,
  String text,
) async {
  await bringIntoView(tester, finder);
  // The field may have lost the keyboard since it was typed into last, as when
  // it was disabled meanwhile. Then it needs to ask for it again.
  tester.binding.focusedEditable = null;
  await tester.enterText(finder, text);
  await tester.pump();
}

/// Whether the test runs on a phone, with the core library of the app's package.
final onPhone = Platform.isAndroid || Platform.isIOS;

/// Loads the core library built for this machine. The bindings would look
/// in rust/target/release/, so the path is given explicitly:
/// `cargo build -p usir-ffi` in core/ puts the library in core/target/debug/,
/// or `USIR_FFI_LIBRARY` names another file.
Future<void> loadHostCore() async {
  final override = Platform.environment['USIR_FFI_LIBRARY'];
  final path = (override != null && override.isNotEmpty)
      ? override
      : '../core/target/debug/${_libraryName()}';
  if (!File(path).existsSync()) {
    throw StateError(
      'no core library at $path: run `cargo build -p usir-ffi` in core/ '
      'first, or set USIR_FFI_LIBRARY',
    );
  }
  await RustLib.init(externalLibrary: ExternalLibrary.open(path));
}

String _libraryName() {
  if (Platform.isMacOS) return 'libusir_ffi.dylib';
  if (Platform.isWindows) return 'usir_ffi.dll';
  return 'libusir_ffi.so';
}
