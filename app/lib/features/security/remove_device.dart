// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../account/reauth.dart';
import 'l10n/security_localizations.dart';

/// Logs the device [deviceId] out of the account once the user has confirmed
/// it: a key identity in a dialog, because its key vouches for it, and
/// everybody else by showing once more that the account is theirs. True when
/// the device is gone. [action] asks the core library, and knows why when
/// that fails ([removeDeviceErrorText]).
Future<bool> removeDevice(
  BuildContext context, {
  required String deviceId,
  required bool isKeyIdentity,
  required UserAction action,
}) async {
  final texts = SecurityLocalizations.of(context);
  final security = CoreScope.of(context).security();
  final about = texts.securityDeviceRemoveText(isKeyIdentity ? 'key' : 'other');
  if (isKeyIdentity) {
    final sure = await confirm(
      context,
      title: texts.securityDeviceRemove,
      text: about,
      confirmLabel: texts.securityDeviceRemoveGo,
      danger: true,
    );
    if (!sure || !context.mounted) return false;
  }
  Reauth? reauth;
  final went = await action.run(
    () async => reauth = await security.removeDevice(deviceId: deviceId),
  );
  if (!went || !context.mounted) return false;
  return switch (reauth) {
    null => true,
    final reauth => verifyAgain(
      context,
      reauth: reauth,
      texts: ReauthTexts(
        heading: texts.securityDeviceRemove,
        intro: about,
        action: texts.securityDeviceRemoveGo,
        describe: removeDeviceErrorText,
      ),
    ),
  };
}

/// What to tell the user when [removeDevice] failed with [error]; null when
/// the usual text says it.
String? removeDeviceErrorText(BuildContext context, UsirError error) =>
    error.kind == ErrorKind.notFound
    ? SecurityLocalizations.of(context).securityDeviceGone
    : null;
