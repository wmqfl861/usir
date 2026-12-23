// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/system_services.dart';
import '../me/setting_rows.dart';
import 'l10n/security_localizations.dart';

/// The switch for the app lock. The user unlocks before it is turned on or
/// off: only they know the way in, and nobody else can take it away.
class AppLockSwitch extends StatelessWidget {
  const AppLockSwitch({super.key, required this.value});

  /// Whether it is on; null while nobody knows.
  final bool? value;

  static Future<bool> _mayChange(BuildContext context, bool on) async {
    final texts = SecurityLocalizations.of(context);
    final check = await AppLock.ask(
      context,
      reason: on ? texts.securityAppLockOn : texts.securityAppLockOff,
    );
    // Without a screen lock there is nothing to turn on, and nothing that
    // keeps anybody from turning it off.
    if (!on || check != OwnerCheck.noScreenLock) {
      return check != OwnerCheck.closed;
    }
    if (context.mounted) {
      await tell(
        context,
        title: texts.securityNoScreenLockTitle,
        text: texts.securityNoScreenLockText,
      );
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    final settings = CoreScope.of(context).settings();
    return SettingSwitch(
      leading: const Icon(Icons.lock_outline),
      title: texts.securityAppLock,
      subtitle: defaultTargetPlatform == TargetPlatform.android
          ? texts.securityAppLockTextAndroid
          : texts.securityAppLockText,
      value: value ?? false,
      mayChange: (on) => _mayChange(context, on),
      onChange: value == null ? null : (on) => settings.setAppLock(value: on),
    );
  }
}
