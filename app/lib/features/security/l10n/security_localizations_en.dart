// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'security_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class SecurityLocalizationsEn extends SecurityLocalizations {
  SecurityLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get securityLockedTitle => 'U社 is locked';

  @override
  String get securityLockedText =>
      'Open it with your fingerprint, your face or the screen lock of this phone.';

  @override
  String get securityUnlock => 'Unlock';

  @override
  String get securityUnlockReason => 'Unlock U社';

  @override
  String get securityLockUseless =>
      'This phone has no screen lock, so the app lock does nothing at the moment.';

  @override
  String get securityAppLock => 'App lock';

  @override
  String get securityAppLockText =>
      'Each time you open the app, unlock it with your fingerprint, face or screen lock.';

  @override
  String get securityAppLockOn => 'Turn on the app lock';

  @override
  String get securityAppLockOff => 'Turn off the app lock';

  @override
  String get securityNoScreenLockTitle => 'Set up a screen lock first';

  @override
  String get securityNoScreenLockText =>
      'The app lock uses the screen lock of this phone, and it has none yet. Set one up in the settings of the phone, then come back and turn on the app lock.';
}
