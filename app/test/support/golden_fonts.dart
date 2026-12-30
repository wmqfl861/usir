// SPDX-License-Identifier: AGPL-3.0-only

// Fonts for the screenshot tests. Flutter's test font draws every letter as
// a box; the screenshot tests draw text with the font of test/fonts/ (a
// subset of Noto Sans CJK SC under SIL OFL 1.1, see test/fonts/README.md)
// and icons with the icon fonts of the app's assets.

import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';

/// The test font; `flutter test` runs in app/.
const goldenFontFile = 'test/fonts/UsirTestSans-Regular.otf';

/// Loads the test font, or [files] instead of it, as Roboto, the family of
/// Material's text styles, and every font of the app's FontManifest.json, such
/// as the Material icons. Fonts stay loaded for the rest of the test file.
Future<void> loadGoldenFonts([
  List<String> files = const [goldenFontFile],
]) async {
  final text = FontLoader('Roboto');
  for (final file in files.map(File.new)) {
    if (!file.existsSync()) {
      throw StateError('no font at ${file.path}: see test/fonts/README.md');
    }
    text.addFont(Future.value(ByteData.sublistView(file.readAsBytesSync())));
  }
  await text.load();

  final manifest = json.decode(
    await rootBundle.loadString('FontManifest.json'),
  ) as List<dynamic>;
  for (final family in manifest.cast<Map<String, dynamic>>()) {
    final loader = FontLoader(family['family'] as String);
    for (final font
        in (family['fonts'] as List<dynamic>).cast<Map<String, dynamic>>()) {
      loader.addFont(rootBundle.load(font['asset'] as String));
    }
    await loader.load();
  }
}
