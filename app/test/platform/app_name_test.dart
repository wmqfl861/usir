// SPDX-License-Identifier: AGPL-3.0-only

/// There is one U社 for every country, on both systems, and that is all it is
/// called. The website's texts are looked through by its own tests
/// (web/site/test/editions.test.ts).
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// How a second edition would be told from this one.
final _edition = RegExp(
  '(海外|国际|国内|大陆|中国)版'
  '|(overseas|international|global|mainland|china) (edition|version)',
  caseSensitive: false,
);

/// The files under [directory] whose name ends in [ending].
List<File> _files(String directory, String ending) => [
  for (final entry in Directory(directory).listSync(recursive: true))
    if (entry is File && entry.path.endsWith(ending)) entry,
];

void main() {
  test('iOS shows one name in every language', () {
    final plist = File('ios/Runner/Info.plist').readAsStringSync();
    expect(
      plist,
      contains(RegExp(r'<key>CFBundleDisplayName</key>\s*<string>U社</string>')),
    );
    final languages = _files('ios/Runner', 'InfoPlist.strings');
    expect(languages, hasLength(2));
    for (final strings in languages) {
      expect(
        strings.readAsStringSync(),
        isNot(contains('CFBundle')),
        reason: '${strings.path} has a name for one language',
      );
    }
  });

  test('Android shows the same one', () {
    expect(
      File('android/app/src/main/AndroidManifest.xml').readAsStringSync(),
      contains(r'android:label="${label}"'),
    );
    // The app for measurements stands beside the real one on a tester's phone.
    expect(
      File('android/app/build.gradle.kts').readAsStringSync(),
      contains(
        'manifestPlaceholders["label"] = if (measuring) "U社测量" else "U社"',
      ),
    );
  });

  test('no text speaks of another edition', () {
    final texts = _files('lib', '.arb');
    expect(texts, hasLength(greaterThan(20)));
    for (final text in texts) {
      expect(
        _edition.stringMatch(text.readAsStringSync()),
        isNull,
        reason: text.path,
      );
    }
  });
}
