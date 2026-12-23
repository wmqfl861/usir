// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/security.dart';

/// A key file to write and to check, for the pages that do it: of a new key
/// (`NewKey`), or another one of the key that is in use (`SecurityApi`).
class KeyFileJob {
  const KeyFileJob({
    required this.save,
    required this.check,
    required this.onChecked,
  });

  /// Writes the file.
  final Future<void> Function({required String path, required String password})
  save;

  /// Reads a file, and says whose key it holds.
  final Future<KeyBackupCheck> Function({
    required String path,
    required String password,
  })
  check;

  /// Goes on once a file has turned out to be a good backup: of the key in
  /// use, or of the next one.
  final void Function(BuildContext context, KeyBackupCheck check) onChecked;
}
