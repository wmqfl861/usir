// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../keys/l10n/keys_localizations.dart';
import '../recovery/l10n/recovery_localizations.dart';
import 'l10n/security_localizations.dart';

/// What has happened, in a line.
String alertTitle(BuildContext context, SecurityAlert alert) {
  final texts = SecurityLocalizations.of(context);
  return switch (alert) {
    SecurityAlert.keyLeaked => texts.securityAlertKeyLeaked,
    SecurityAlert.identityReplaced => texts.securityAlertReplaced,
    SecurityAlert.identityRebuilt => texts.securityAlertRebuilt,
    SecurityAlert.oldKeyUsed => texts.securityAlertOldKey,
    SecurityAlert.earlierMessagesLost => texts.securityAlertMessagesLost,
    SecurityAlert.keyHistoryMissing => texts.securityAlertHistory,
    SecurityAlert.keyUnreadable => texts.securityAlertUnreadable,
    SecurityAlert.updateNeeded => texts.securityAlertUpdate,
    SecurityAlert.keyReplaced => KeysLocalizations.of(context).keysReplaced,
    SecurityAlert.recoveryMissing => texts.securityAlertRecovery,
  };
}

/// What that means, and what helps.
String alertText(BuildContext context, SecurityAlert alert) {
  final texts = SecurityLocalizations.of(context);
  return switch (alert) {
    SecurityAlert.keyLeaked => texts.securityAlertKeyLeakedText,
    SecurityAlert.identityReplaced => texts.securityAlertReplacedText,
    SecurityAlert.identityRebuilt => texts.securityAlertRebuiltText,
    SecurityAlert.oldKeyUsed => texts.securityAlertOldKeyText,
    SecurityAlert.earlierMessagesLost => texts.securityAlertMessagesLostText,
    SecurityAlert.keyHistoryMissing => texts.securityAlertHistoryText,
    SecurityAlert.keyUnreadable => texts.securityAlertUnreadableText,
    SecurityAlert.updateNeeded => texts.securityAlertUpdateText,
    SecurityAlert.keyReplaced => KeysLocalizations.of(context).keysReplacedText,
    SecurityAlert.recoveryMissing => RecoveryLocalizations.of(
      context,
    ).recoveryIntro,
  };
}

/// Danger when somebody else has the account in hand, a hint when nothing has
/// to be done at once.
Tone alertTone(SecurityAlert alert) => switch (alert) {
  SecurityAlert.keyLeaked || SecurityAlert.identityReplaced => Tone.danger,
  SecurityAlert.identityRebuilt ||
  SecurityAlert.oldKeyUsed ||
  SecurityAlert.keyHistoryMissing ||
  SecurityAlert.keyUnreadable => Tone.warning,
  SecurityAlert.earlierMessagesLost ||
  SecurityAlert.updateNeeded ||
  SecurityAlert.keyReplaced ||
  SecurityAlert.recoveryMissing => Tone.info,
};
