// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/platform/notices_of_google.dart';

/// The assets of an app that has [file] with the notices, or none.
class _Assets extends CachingAssetBundle {
  _Assets(this.file);

  final String? file;

  @override
  Future<ByteData> load(String key) async {
    final file = this.file;
    if (key != 'notices_of_google.json' || file == null) {
      throw FlutterError('Unable to load asset: "$key".');
    }
    return ByteData.sublistView(utf8.encode(file));
  }
}

void main() {
  tearDown(LicenseRegistry.reset);

  Future<List<(String, String)>> notices(String? file) async {
    LicenseRegistry.reset();
    addNoticesOfGoogle(_Assets(file));
    return [
      await for (final entry in LicenseRegistry.licenses)
        (
          entry.packages.join(', '),
          entry.paragraphs.map((paragraph) => paragraph.text).join('\n'),
        ),
    ];
  }

  test('lists the open source in the libraries of Google', () async {
    final file = jsonEncode([
      {
        'names': ['Checker', 'Dagger'],
        'text': 'Apache License\n\nVersion 2.0',
      },
      {
        'names': ['JSR 305'],
        'text': 'Copyright © somebody',
      },
    ]);
    expect(await notices(file), [
      ('Checker, Dagger', 'Apache License\nVersion 2.0'),
      ('JSR 305', 'Copyright © somebody'),
    ]);
  });

  test('adds nothing to an app without such libraries', () async {
    expect(await notices(null), isEmpty);
  });
}
