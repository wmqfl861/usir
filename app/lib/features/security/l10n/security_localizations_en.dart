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

  @override
  String get securityAccount => 'Account and backup';

  @override
  String get securityLogin => 'Login';

  @override
  String get securityLoginKey => 'Logs in with the 12 words or a key file';

  @override
  String get securityIsSet => 'Set';

  @override
  String get securityNotSet => 'Not set';

  @override
  String get securityGuard => 'Login passphrase';

  @override
  String get securityGuardIntro =>
      'Phone numbers are given to other people, and mailboxes get broken into. With a passphrase, a login on a new phone needs more than the code, which keeps those people out.';

  @override
  String get securityGuardSetAt => 'Last set';

  @override
  String get securityGuardForgotten =>
      'If you forget it, change it or turn it off here: that takes a code, not the old passphrase.';

  @override
  String get securityGuardSet => 'Set a passphrase';

  @override
  String get securityGuardChange => 'Change the passphrase';

  @override
  String get securityGuardRemove => 'Turn it off';

  @override
  String get securityGuardWrongTitle =>
      'Somebody got your login passphrase wrong';

  @override
  String securityGuardWrong(int count, String time, String method) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count times',
      one: 'once',
    );
    String _temp1 = intl.Intl.selectLogic(method, {
      'email': 'change the password of your mailbox now',
      'other': 'ask your carrier now whether your number was moved to another SIM card',
    });
    return 'It happened $_temp0, last on $time. The passphrase is only asked for after the right code. If that wasn’t you, somebody can read the codes sent to you: $_temp1.';
  }

  @override
  String get securityGuardNewHeading => 'Set a login passphrase';

  @override
  String get securityGuardChangeHeading => 'Change the login passphrase';

  @override
  String get securityGuardRemoveHeading => 'Turn off the login passphrase';

  @override
  String get securityGuardNewIntro =>
      'At least 8 characters; a few unrelated words in a row work well. Don’t use the password of your mailbox, your number or a birthday. Remember it well: if you lose this phone and have forgotten it, only the operator of your server can help.';

  @override
  String get securityGuardNew => 'Passphrase';

  @override
  String get securityGuardNewHint => 'At least 8 characters';

  @override
  String get securityGuardWeak =>
      'Too easy to guess. Choose another one: no common passphrase, and neither your address nor your number.';

  @override
  String get securityGuardOthers =>
      'This logs out every other device of this account, and also one that is logging in right now.';

  @override
  String get securityGuardChangeText =>
      'The new passphrase counts once you have confirmed it. Every other device of this account is logged out then.';

  @override
  String get securityGuardRemoveText =>
      'After that, a login on a new phone only needs the code.';

  @override
  String get securityGuardIsSet => 'Login passphrase set';

  @override
  String get securityGuardIsOff => 'Login passphrase turned off';

  @override
  String get securityLostPhone => 'If you lose this phone';

  @override
  String get securityLostPhoneText =>
      'Enter it after you log in on a new phone, to carry on with this account there and to get back the messages that are still on the server.';

  @override
  String get securityRecoveryKey => 'Recovery key';

  @override
  String get securityRecoveryPassword => 'Recovery password';

  @override
  String get securityRecoveryMissing => 'No recovery key';

  @override
  String get securityRecoveryMissingText =>
      'If you lose this phone, your messages are lost, and nobody can bring them back for you.';

  @override
  String get securityRecoverySetUp => 'Set one up';

  @override
  String get securityRecoveryNotHeld =>
      'This phone doesn’t have the encryption keys of this account yet. Once you have brought them over with your old phone, a backup file or the recovery key, you can change the recovery key here.';

  @override
  String get securityIdentityBackup => 'Identity backup';

  @override
  String get securityIdentityBackupText =>
      'If you lose this phone, you log in with your backup and get back the messages that are still on the server. Check now and then that you still have it and that it is right.';
}
