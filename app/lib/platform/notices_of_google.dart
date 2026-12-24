// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// Adds what Google's closed libraries say of the open source in them to the
/// licences that [LicenseRegistry] has. Only the app of the Android stores has
/// such libraries, and only there is the file, which its build makes
/// (`app/android/app/build.gradle.kts`).
void addNoticesOfGoogle([AssetBundle? assets]) =>
    LicenseRegistry.addLicense(() async* {
      final String file;
      try {
        file = await (assets ?? rootBundle).loadString(
          'notices_of_google.json',
          cache: false,
        );
      } on FlutterError {
        return;
      }
      for (final entry in jsonDecode(file) as List<dynamic>) {
        final {'names': List<dynamic> names, 'text': String text} =
            entry as Map<String, dynamic>;
        yield LicenseEntryWithLineBreaks(names.cast(), text);
      }
    });
