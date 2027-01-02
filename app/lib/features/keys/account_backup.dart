// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import 'key_file_job.dart';
import 'l10n/keys_localizations.dart';

/// The key files of the key identity on this phone, for the pages that save
/// and check them. Whatever the user does there, the account stays as it is.
KeyFileJob accountKeyFile(SecurityApi security) => KeyFileJob(
  save: security.saveKeyFile,
  check: security.checkKeyFile,
  onChecked: tellGoodBackup,
);

/// Says that a backup of the account is good, and closes the page that has
/// checked it with true.
Future<void> tellGoodBackup(BuildContext context, KeyBackupCheck check) async {
  final texts = KeysLocalizations.of(context);
  await tell(
    context,
    title: texts.keysRegisterHeading,
    text: check == KeyBackupCheck.next
        ? texts.keysBackupNext
        : texts.keysBackupGood,
  );
  if (context.mounted) closePageOf(context, true);
}
