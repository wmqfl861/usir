// SPDX-License-Identifier: AGPL-3.0-only

// Helpers that the tests against the mock core and against the real core
// library share.

import 'dart:io';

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
  for (var i = 0; i < attempts; i++) {
    await tester.pump();
    if (finder.evaluate().isNotEmpty) return;
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 20)),
    );
  }
  final texts = [
    for (final text in tester.widgetList<RichText>(find.byType(RichText)))
      text.text.toPlainText(),
  ];
  fail('nothing found for $finder; on the screen: ${texts.join(' | ')}');
}

/// Taps what [finder] finds once it is there and its page has come to its
/// place, after scrolling to it if need be.
Future<void> tapWhenFound(WidgetTester tester, Finder finder) async {
  await _bringIntoView(tester, finder);
  // A short message at the bottom of the screen lies over it for a moment.
  for (var i = 0; i < 20 && finder.hitTestable().evaluate().isEmpty; i++) {
    await tester.pump(const Duration(milliseconds: 500));
  }
  await tester.tap(finder);
}

Future<void> _bringIntoView(WidgetTester tester, Finder finder) async {
  await pumpUntilFound(tester, finder);
  await tester.pumpAndSettle();
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
}

/// Scrolls the page to what [finder] finds, once the page has come to its
/// place: a long one builds its end only when that comes near.
Future<void> scrollTo(WidgetTester tester, Finder finder) async {
  await tester.pumpAndSettle();
  await tester.scrollUntilVisible(
    finder,
    200,
    scrollable: find.byType(Scrollable).first,
  );
}

/// Types [text] into the field that [finder] finds, once it is there and its
/// page has come to its place, after scrolling to it if need be.
Future<void> typeWhenFound(
  WidgetTester tester,
  Finder finder,
  String text,
) async {
  await _bringIntoView(tester, finder);
  await tester.enterText(finder, text);
  await tester.pump();
}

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
