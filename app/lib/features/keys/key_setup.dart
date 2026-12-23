// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import 'key_file_job.dart';

/// A new key while the user makes a backup of it, shared by the pages for
/// that: for a new account, or in place of the present key of one.
class KeySetup {
  KeySetup({
    required this._key,
    required this._makeAnother,
    required this.onBackedUp,
    this.replaces = false,
  });

  NewKey _key;
  final Future<NewKey> Function(MnemonicLanguage language) _makeAnother;

  /// Goes on once a backup of the key has been checked.
  final void Function(BuildContext context) onBackedUp;

  /// Whether it is to take the place of the key that an account has.
  final bool replaces;

  /// A key file of the key.
  KeyFileJob get file => KeyFileJob(
    save: key.saveKeyFile,
    check: ({required path, required password}) async =>
        await key.checkKeyFile(path: path, password: password)
        ? KeyBackupCheck.current
        : KeyBackupCheck.other,
    onChecked: (context, _) => onBackedUp(context),
  );

  /// The key.
  NewKey get key => _key;

  /// Drops the key and makes another one, whose words are in [language].
  /// When it fails there may be no key at all until it goes through.
  Future<void> makeAnother(MnemonicLanguage language) async =>
      _key = await _makeAnother(language);
}

/// The language that the words of a new key come in at first: the one of
/// the app.
MnemonicLanguage wordLanguage(BuildContext context) =>
    Localizations.localeOf(context).languageCode == 'zh'
    ? MnemonicLanguage.chineseSimplified
    : MnemonicLanguage.english;
