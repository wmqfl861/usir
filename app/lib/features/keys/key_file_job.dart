// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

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

  /// Reads a file back; false when it holds another key.
  final Future<bool> Function({required String path, required String password})
  check;

  /// Goes on once a file has been checked.
  final void Function(BuildContext context) onChecked;
}
