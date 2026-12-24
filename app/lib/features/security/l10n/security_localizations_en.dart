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
    return 'It happened $_temp0, last on $time. The passphrase is only asked for after the right code. If that was not you, somebody can read the codes sent to you: $_temp1.';
  }

  @override
  String get securityGuardNewHeading => 'Set a login passphrase';

  @override
  String get securityGuardChangeHeading => 'Change the login passphrase';

  @override
  String get securityGuardRemoveHeading => 'Turn off the login passphrase';

  @override
  String get securityGuardNewIntro =>
      'At least 8 characters; a few unrelated words in a row work well. Do not use the password of your mailbox, your number or a birthday. Remember it well: if you lose this phone and have forgotten it, only the operator of your server can help.';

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
  String get securitySettingUp => 'Encryption is still being set up';

  @override
  String get securitySettingUpText =>
      'This needs the server, and then finishes by itself. There is nothing for you to do.';

  @override
  String get securitySettingUpAgainText =>
      'Setting up encryption anew is not finished yet. It needs the server, and then carries on by itself. Until it is done, your old recovery key or password may still work.';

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
      'This phone does not have the encryption keys of this account yet. Bring them over first, with your old phone, a backup file, or the recovery key or password. Then you can set a new one here.';

  @override
  String get securityIdentityBackup => 'Identity backup';

  @override
  String get securityIdentityBackupText =>
      'If you lose this phone, you log in with your backup and get back the messages that are still on the server. Check now and then that you still have it and that it is right.';

  @override
  String get securityDevices => 'Logged-in devices';

  @override
  String get securityThisPhone => 'This phone';

  @override
  String get securityOtherDevices => 'Other devices';

  @override
  String get securityDevicesNone =>
      'No other device is logged in to this account.';

  @override
  String get securityDevicesNote =>
      'Each device chose its name when it logged in, so the name proves nothing. Tap a device to remove it.';

  @override
  String get securityDeviceNoName => 'Device without a name';

  @override
  String get securityDeviceTakingOver => 'Logging in to this account now';

  @override
  String securityDeviceSeen(String time) {
    return 'Last online: $time';
  }

  @override
  String get securityDeviceNotSeen => 'Last online: not known';

  @override
  String get securityDeviceSeenTitle => 'Last online';

  @override
  String get securityDeviceNeverSeen => 'Not known';

  @override
  String get securityDeviceVerification => 'Verification';

  @override
  String get securityDeviceVerified => 'Verified';

  @override
  String get securityDeviceUnverified => 'Not verified';

  @override
  String securityDeviceWarning(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'If not, somebody has your 12 words or your key file: remove the device, then replace the key.',
      'other': 'If not, somebody got into your account: remove the device, then change the password of your mailbox, Google or Apple account. If you log in with codes, also set a login passphrase.',
    });
    return 'It cannot read encrypted messages. If it is a new phone on which you are logging in right now, go on there. $_temp0';
  }

  @override
  String get securityDeviceRemove => 'Remove this device';

  @override
  String securityDeviceRemoveText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'It is logged out at once. Its messages and its key stay on it: whoever holds it can read the messages and log in again with the key. If the phone was lost or taken away, also replace the key afterwards.',
      'other': 'It is logged out at once. The messages that are on it stay there, and whoever holds it can still read them.',
    });
    return '$_temp0';
  }

  @override
  String get securityDeviceRemoveGo => 'Remove';

  @override
  String get securityDeviceRemoved => 'Device removed';

  @override
  String get securityDeviceGone =>
      'This device is not logged in to the account any more.';

  @override
  String get securityLogOut => 'Log out';

  @override
  String get securityLogOutText =>
      'After that, this phone gets no new messages and sends none. The account stays, and you can log in again.';

  @override
  String get securityMessagesHere => 'Messages on this phone';

  @override
  String get securityMessagesKeep => 'Keep them';

  @override
  String get securityMessagesKeepLogOut =>
      'You can read them, and go on with them once you log in again.';

  @override
  String get securityMessagesKeepDelete => 'You can still read them.';

  @override
  String get securityMessagesDelete => 'Delete them all';

  @override
  String get securityMessagesDeleteText =>
      'Messages, keys and settings are deleted from this phone. Private messages that went directly from phone to phone are nowhere else and cannot be brought back.';

  @override
  String get securityLogOutKeyLeaves => 'The key does not stay on this phone';

  @override
  String get securityLogOutKeyLeavesText =>
      'To log in again you need your 12 words or your key file. Without them the account is gone for good. Check your backup first.';

  @override
  String get securityLogOutCheck => 'Check it';

  @override
  String get securityLogOutNoRecovery =>
      'After you log in again, nobody can read the encrypted messages on the server, not even you. Set up a recovery key before you log out.';

  @override
  String get securityLogOutSure => 'Do you have a backup?';

  @override
  String get securityLogOutSureText =>
      'Without the 12 words or the key file, the account is gone once you log out.';

  @override
  String get securityLogOutSureGo => 'Yes, log out';

  @override
  String get securityLogOutDelete => 'Log out and delete the messages?';

  @override
  String get securityLogOutDeleteText =>
      'The messages, keys and settings of this account are deleted from this phone and cannot be brought back.';

  @override
  String get securityLogOutDeleteGo => 'Log out and delete';

  @override
  String get securityLoggedOut => 'Logged out';

  @override
  String get securityRemoveAccount => 'Remove the account from this phone';

  @override
  String get securityRemoveAccountText =>
      'The messages and settings of this account are deleted from this phone and cannot be brought back. After that you can log in to another account.';

  @override
  String get securityDelete => 'Delete account';

  @override
  String get securityDeleteText => 'Deleting the account cannot be undone.';

  @override
  String securityDeleteOwns(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'You still own $count communities',
      one: 'You still own a community',
    );
    return '$_temp0';
  }

  @override
  String get securityDeleteOwnsText =>
      'First hand over or dissolve every community you own.';

  @override
  String get securityDeleteOwnsSuspended =>
      'First hand over or dissolve every community you own. While the account is suspended you can do neither: if you do not want to wait until that is over, ask the operator of your server to close them.';

  @override
  String get securityDeleteOwnsError =>
      'This account still owns communities. First hand over or dissolve them.';

  @override
  String get securityDeleteAfter => 'What happens';

  @override
  String get securityDeleteLeaves =>
      'You leave every device, chat and community';

  @override
  String get securityDeleteLeavesText =>
      'Your name and picture are cleared, too.';

  @override
  String get securityDeleteStays => 'Your messages stay';

  @override
  String get securityDeleteStaysText =>
      'Whoever was in a chat at the time can still see them; people who join later cannot. Copies on other servers cannot be deleted.';

  @override
  String get securityDeleteId => 'The account ID is used up';

  @override
  String securityDeleteIdText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'Nobody can register it again, not even you: your key cannot register on this server any more.',
      'other': 'Nobody can register it again. The email address, phone number, or Google or Apple account can register again and gets a new account.',
    });
    return '$_temp0';
  }

  @override
  String get securityDeleteVerify =>
      'As soon as you are verified, the account is deleted. There is no way back.';

  @override
  String get securityDeleteGuard =>
      'The code is right. This account has a login passphrase, and deleting the account needs it, too.';

  @override
  String get securityDeleteGuardForgot =>
      'Go back to “Me” and open “Account and backup”. There you can change the passphrase or turn it off with a code. Then come back here.';

  @override
  String get securityDeleteSure => 'Delete the account?';

  @override
  String get securityDeleteSureText =>
      'The account is deleted at once, and there is no way back.';

  @override
  String get securityDeleted => 'Account deleted';

  @override
  String get securityDeletedKept =>
      'The messages on this phone are still there to read. You can delete them under “Me”.';

  @override
  String get securityDeletedAll =>
      'The messages on this phone are deleted, too.';

  @override
  String get securityDeletedApple => 'One step is left for you';

  @override
  String get securityDeletedAppleText =>
      'U社 is still on Apple’s list of the apps you sign in to with Apple, and the server cannot take it off. On your iPhone, open Settings, tap your name, tap Sign in with Apple, choose U社 and tap Delete.';

  @override
  String get securityDeletedAppleHelp => 'Apple’s instructions';

  @override
  String get securityDeletedAppleUrl =>
      'https://support.apple.com/en-us/102571';

  @override
  String get securityDone => 'OK';

  @override
  String get securityNewPhoneStrip => 'Another phone is logging in as you';

  @override
  String get securityNewPhone => 'Another phone is logging in';

  @override
  String get securityNewPhoneText =>
      'Once that is done, the account is used on that phone, and this one is logged out.';

  @override
  String get securityNewPhoneNameNote =>
      'It chose this name itself, so the name proves nothing.';

  @override
  String get securityNewPhoneYou => 'Is it you?';

  @override
  String get securityNewPhoneYouText =>
      'Then go on with it there. It tells you if there is anything to do here.';

  @override
  String get securityNewPhoneNotYou => 'Not you?';

  @override
  String securityNewPhoneNotYouText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'email': 'Then somebody can read the codes in your mailbox. Set a login passphrase right away: it logs that phone out, and every later login needs it. Then change the password of your mailbox.',
      'emailGuard': 'Then somebody can read the codes in your mailbox and knows your login passphrase. Change the passphrase right away, which logs that phone out. Then change the password of your mailbox.',
      'phone': 'Then somebody gets your text messages. Set a login passphrase right away: it logs that phone out, and every later login needs it. Then ask your carrier whether somebody else was given your number.',
      'phoneGuard': 'Then somebody gets your text messages and knows your login passphrase. Change the passphrase right away, which logs that phone out. Then ask your carrier whether somebody else was given your number.',
      'google': 'Then somebody is in your Google account. Remove that phone right away, then change the password of your Google account.',
      'apple': 'Then somebody is in your Apple account. Remove that phone right away, then change the password of your Apple account.',
      'key': 'Then somebody has your 12 words or your key file. Remove that phone right away, then replace the key.',
      'other': 'Remove that phone right away.',
    });
    return '$_temp0';
  }

  @override
  String get securityNewPhoneSetGuard => 'Not me: set a passphrase';

  @override
  String get securityNewPhoneChangeGuard => 'Not me: change the passphrase';

  @override
  String get securityNewPhoneRemove => 'Not me: remove that phone';

  @override
  String get securityNewPhoneOnlyRemove => 'Only remove that phone';

  @override
  String get securityNewPhoneOver => 'That phone is no longer logging in';

  @override
  String get securityNewPhoneOverText =>
      'The account is still on this phone, as before.';

  @override
  String get securityNewPhoneAfter => 'If it was not you';

  @override
  String securityNewPhoneAfterText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'email': 'Change the password of your mailbox now if you have not done so: somebody can read the codes in it.',
      'phone': 'Ask your carrier whether somebody else was given your number: somebody gets your text messages.',
      'google': 'Change the password of your Google account now if you have not done so: somebody can get into it.',
      'apple': 'Change the password of your Apple account now if you have not done so: somebody can get into it.',
      'key': 'Replace the key: they have your 12 words or your key file and can log in again at any time.',
      'other': 'Look through “Logged-in devices” for any that you do not know.',
    });
    return '$_temp0';
  }

  @override
  String get securityRemovedText => 'The chats and keys on it are still there.';

  @override
  String get securityRemovedLost => 'Was it lost or taken?';

  @override
  String securityRemovedLostText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'Whoever has it can log in again with the key on it. Replace the key, and they no longer can.',
      'other': 'Whoever has it may have got the encryption keys of the account, and could pose as you or read later messages with them. Set up encryption anew, and what they have is worth nothing.',
    });
    return '$_temp0';
  }

  @override
  String get securityRemovedStranger => 'You do not know it?';

  @override
  String get securityRemovedStrangerText =>
      'Then somebody has your 12 words or a key file and can log in again at any time. Replace the key, and they no longer can.';

  @override
  String get securityRemovedFine => 'No need, I have the device';

  @override
  String get securityAlerts => 'Security notices';

  @override
  String get securityAlertKeyLeaked =>
      'Somebody replaced the key of this account';

  @override
  String get securityAlertKeyLeakedText =>
      'Somebody else has your 12 words or a key file. Replace the key now: afterwards, what they have no longer logs in.';

  @override
  String get securityAlertKeyLeakedYou => 'Did you do it on another phone?';

  @override
  String get securityAlertKeyLeakedYouText =>
      'Then log out on this phone, and log in again with the new backup.';

  @override
  String get securityAlertReplaced => 'Encryption was set up anew elsewhere';

  @override
  String get securityAlertReplacedText =>
      'You may have done that on another phone, or somebody has got into your account. Until you know, do not let another phone verify this one.';

  @override
  String get securityAlertReplacedNotMe => 'It was not me';

  @override
  String get securityAlertReplacedMe => 'It was me';

  @override
  String get securityAlertRebuilt => 'The app set up encryption anew';

  @override
  String get securityAlertRebuiltText =>
      'The key of this account was replaced before, and the server did not give back what belongs to the new one, so the app made it anew. Contacts have to confirm you again, and whoever has checked your code in person has to do that again. Old messages that are only on the server may not open any more.';

  @override
  String get securityAlertOldKey => 'Somebody used your old key';

  @override
  String get securityAlertOldKeyText =>
      'They posed as you with it, and the server showed that to others. Contacts who saw it get a warning, which goes away only once they have checked your code in person. The app has put it right already, and replacing the key again does not help.';

  @override
  String get securityAlertMessagesLost =>
      'A new phone will not get some old messages';

  @override
  String get securityAlertMessagesLostText =>
      'When the key was replaced, the server did not give back all of their keys. You can still read them on this phone. When you change phones, transfer them from this one or use a backup file.';

  @override
  String get securityAlertHistory => 'Contacts cannot check your identity';

  @override
  String get securityAlertHistoryText =>
      'The key of this account was replaced before, but this phone cannot find out how and has no proof of it. Import a key file or backup file from after the last time you replaced the key.';

  @override
  String get securityAlertUnreadable =>
      'This phone cannot read the key of the account';

  @override
  String get securityAlertUnreadableText =>
      'Log in again with your backup to put it right. First check that the backup you have is good, and only then log out.';

  @override
  String get securityAlertUnreadableGood =>
      'The backup is good. Now log out, and log in again with it.';

  @override
  String get securityAlertUnreadableNone => 'Without a backup, do not log out';

  @override
  String get securityAlertUnreadableNoneText =>
      'Nobody could get into this account again, not even you. While you stay logged in, you can read the chats on this phone.';

  @override
  String get securityAlertUpdate => 'Please update the app';

  @override
  String get securityAlertUpdateText =>
      'This account has been used with a newer version of the app, and this version cannot read some of what it left. An update puts that right.';

  @override
  String get securityIntruder => 'Somebody got into your account';

  @override
  String get securityIntruderText =>
      'Do these things one after the other. If another phone asks to be verified, always decline.';

  @override
  String get securityIntruderDevices => 'Remove devices you do not know';

  @override
  String get securityIntruderDevicesText => 'Look through “Logged-in devices”.';

  @override
  String securityIntruderLogin(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'google': 'Change the password of your Google account',
      'apple': 'Change the password of your Apple account',
      'guard': 'Change the login passphrase',
      'other': 'Set a login passphrase',
    });
    return '$_temp0';
  }

  @override
  String securityIntruderLoginText(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'google': 'They can log in with your Google account.',
      'apple': 'They can log in with your Apple account.',
      'email':
          'They can see the codes in your mailbox. Change its password, too.',
      'phone': 'They get your text messages. Also ask your carrier whether somebody has got a new SIM card for your number.',
      'other': 'Or they will log in again.',
    });
    return '$_temp0';
  }

  @override
  String get securityIntruderResetText =>
      'Then the encryption keys that they put there are worth nothing.';

  @override
  String get securityIntruderKeyText =>
      'They have your 12 words or a key file, and only a new key keeps them out.';

  @override
  String get securityAlertRecovery =>
      'No recovery key: if this phone is lost, so are your messages';

  @override
  String get securityAppLockTextAndroid =>
      'Each time you open the app, unlock it with your fingerprint, face or screen lock. On Android 12 and earlier, this also turns off screenshots.';
}
