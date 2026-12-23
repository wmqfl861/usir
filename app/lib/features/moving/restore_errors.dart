// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../security/intruder_page.dart';
import 'l10n/moving_localizations.dart';

/// The error codes of the core library about what the server has of the
/// account's keys (`core/usir-ffi/src/api/backup.rs`).
abstract final class RestoreErrorCodes {
  /// The account has set up neither a recovery key nor a recovery password.
  static const disabled = 'USIR_MATRIX_RECOVERY_DISABLED';

  /// The server describes them in a way that this app never writes.
  static const paramsRejected = 'USIR_MATRIX_RECOVERY_PARAMS_REJECTED';

  /// The account has a recovery key, and what the user has typed is none.
  static const keyMalformed = 'USIR_MATRIX_RECOVERY_KEY_MALFORMED';

  /// It is not the present recovery key or password of the account.
  static const secretWrong = 'USIR_MATRIX_RECOVERY_SECRET_WRONG';

  /// It is, and the encryption keys of the account are not there.
  static const incomplete = 'USIR_MATRIX_RECOVERY_INCOMPLETE';

  /// It opens other encryption keys than the server shows for the account.
  static const mismatch = 'USIR_MATRIX_CROSS_SIGNING_MISMATCH';

  /// This phone does not have the encryption keys, which it has only just
  /// found out: it needs the recovery key or password, or the old phone.
  static const notHeld = 'USIR_SECURITY_CROSS_SIGNING_NOT_HELD';
}

/// Why restoring from the server did not work, and what the user can do.
class RestoreError extends StatelessWidget {
  const RestoreError({super.key, required this.error, required this.hasPhone});

  /// The error.
  final UsirError error;

  /// Whether the old phone is still logged in.
  final bool hasPhone;

  @override
  Widget build(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    String? text;
    switch (error.code) {
      case RestoreErrorCodes.disabled || RestoreErrorCodes.paramsRejected:
        return NoRecoveryNotice(hasPhone: hasPhone);
      case RestoreErrorCodes.mismatch:
        return NoticeCard(
          tone: Tone.danger,
          title: texts.movingErrorMismatch,
          text: texts.movingErrorMismatchText,
          announce: true,
          actions: [
            UsirButton(
              key: const Key('restore.intruder'),
              label: texts.movingErrorMismatchGo,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: () => openPage<void>(context, const IntruderPage()),
            ),
          ],
        );
      case RestoreErrorCodes.keyMalformed:
        text = texts.movingErrorKeyMalformed;
      case RestoreErrorCodes.secretWrong:
        text = texts.movingErrorSecretWrong;
      case RestoreErrorCodes.incomplete:
        text = texts.movingErrorIncomplete;
    }
    return ErrorNotice(error: error, text: text);
  }
}

/// Says that the user has kept nothing that opens what the server has.
class NoRecoveryNotice extends StatelessWidget {
  const NoRecoveryNotice({super.key, required this.hasPhone});

  /// The same as [RestoreError.hasPhone].
  final bool hasPhone;

  @override
  Widget build(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    return NoticeCard(
      tone: Tone.warning,
      title: texts.movingRecoveryNone,
      text: texts.movingRecoveryNoneText('$hasPhone'),
      announce: true,
    );
  }
}
