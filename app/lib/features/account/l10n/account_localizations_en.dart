// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'account_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class AccountLocalizationsEn extends AccountLocalizations {
  AccountLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get accountSlogan => 'Open-source communities and chats';

  @override
  String get accountServer => 'Server';

  @override
  String get accountServerOfficial => 'Official server';

  @override
  String get accountServerOwn => 'Self-hosted server';

  @override
  String get accountOneWay =>
      'If you have no account yet, this makes one. If you have one, it logs you in.';

  @override
  String get accountWithEmail => 'Continue with email';

  @override
  String get accountWithPhone => 'Continue with phone number';

  @override
  String get accountOnlyLogIn =>
      'This server takes no new accounts right now. You can log in to an account you have.';

  @override
  String accountOnlyLogInWith(String ways) {
    return '$ways: only to log in to an account you have, not to make a new one.';
  }

  @override
  String get accountTerms =>
      'By continuing you confirm that you are at least 16, accept the rules of use and have read the privacy policy.';

  @override
  String get accountRules => 'Rules of use';

  @override
  String get accountPrivacy => 'Privacy policy';

  @override
  String get accountHelp => 'Help and contact';

  @override
  String get accountTakeoverEnded =>
      'Your last login was not completed and has been cancelled. Your account is still on the other phone, and nothing changed there.';

  @override
  String get accountDeletedHere =>
      'Your account has been deleted. Its messages were removed from this phone.';

  @override
  String get accountMethodEmail => 'Email';

  @override
  String get accountMethodPhone => 'Phone number';

  @override
  String get accountMethodGoogle => 'Google account';

  @override
  String get accountMethodApple => 'Apple account';

  @override
  String get accountMethodKey => 'Key identity';

  @override
  String accountMethodInList(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': 'email',
      'phone': 'phone number',
      'google': 'Google account',
      'apple': 'Apple account',
      'other': 'key identity',
    });
    return '$_temp0';
  }

  @override
  String get accountListComma => ', ';

  @override
  String get accountServerHeading => 'Choose a server';

  @override
  String get accountServerIntro =>
      'Your account lives on one server and cannot move to another later. People on different U社 servers can chat with each other and join each other’s communities.';

  @override
  String get accountServerOwnHint =>
      'Run by a community’s owner or another person';

  @override
  String get accountServerName => 'Server name';

  @override
  String get accountServerNameHelper =>
      'Ask its operator, for example chat.example.org';

  @override
  String get accountServerUse => 'Use this server';

  @override
  String get accountServerTrust =>
      'Only use a server run by someone you trust. Its operator cannot read encrypted chats, but does see which communities you are in, who you are in contact with, when you send and receive messages, and your IP address.';

  @override
  String get accountServerSignUp => 'Sign up with';

  @override
  String get accountServerNoSignUp => 'No new accounts';

  @override
  String get accountServerInvite => 'New accounts';

  @override
  String get accountServerInviteNeeded => 'Need an invite code';

  @override
  String get accountServerInviteFree => 'Need no invite code';

  @override
  String get accountServerPrivateDays => 'Private messages';

  @override
  String get accountServerCommunityDays => 'Community messages';

  @override
  String accountServerCommunityDaysHint(int min, int max) {
    return 'By default. The owner can choose $min to $max days';
  }

  @override
  String accountDays(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count days',
      one: '1 day',
    );
    return '$_temp0';
  }

  @override
  String get accountServerRelay => 'Hide IP';

  @override
  String get accountServerRelayYes => 'Available';

  @override
  String get accountServerRelayNo => 'Not available: it has no relay';

  @override
  String get accountServerVersion => 'Server software version';

  @override
  String accountContactTitle(String server) {
    return 'How to reach the operator of $server';
  }

  @override
  String get accountContactPage => 'Web page';

  @override
  String get accountContactText =>
      'The operator left this, and the app has not checked it.';

  @override
  String get accountContactAsking =>
      'Asking the server how to reach its operator';

  @override
  String get accountContactNone =>
      'The operator has not left a contact. You can ask whoever told you about this server.';

  @override
  String get accountAnnouncements => 'Server announcements';

  @override
  String get accountAnnouncementsNone => 'No announcements right now';

  @override
  String get accountEmailHeading => 'Your email address';

  @override
  String get accountEmailIntro =>
      'A 6-digit code will be sent there. The server does not keep the address itself, only a value computed from it that finds your account when you log in. Other users cannot see your address.';

  @override
  String get accountEmailLabel => 'Email address';

  @override
  String get accountPhoneHeading => 'Your phone number';

  @override
  String get accountPhoneIntro =>
      'You will get a 6-digit code by text message. The server does not keep the number itself, only a value computed from it that finds your account when you log in. Other users cannot see your number.';

  @override
  String get accountPhoneLabel => 'Phone number with country code';

  @override
  String get accountPhoneRealName =>
      'Phone numbers from mainland China are registered with the carrier under your real name, so they can be traced to you. If you want to stay anonymous, use an email address or a key identity instead.';

  @override
  String get accountInviteLabel => 'Invite code';

  @override
  String accountInviteHelper(String server) {
    return 'Needed for a new account; ask the operator of $server. Leave it empty if you have an account';
  }

  @override
  String get accountSendCode => 'Send code';

  @override
  String get accountHumanCheck => 'Checking that you are not a robot';

  @override
  String get accountCodeHeading => 'Enter the code';

  @override
  String accountCodeIntro(String address, int minutes) {
    String _temp0 = intl.Intl.pluralLogic(
      minutes,
      locale: localeName,
      other: '$minutes minutes',
      one: '1 minute',
    );
    return 'We sent it to $address. It is valid for $_temp0.';
  }

  @override
  String get accountCodeLabel => '6 digits';

  @override
  String get accountCodeResend => 'Send another code';

  @override
  String accountCodeResendIn(String wait) {
    return 'Send another code in $wait';
  }

  @override
  String get accountCodeResent => 'Another code is on its way';

  @override
  String get accountCodeNone =>
      'No email? Look in your spam folder, and check that the address is right.';

  @override
  String get accountCodeNoneSms =>
      'No text message? Check that the number is right and that you have reception.';

  @override
  String get accountGuardHeading => 'Enter the login passphrase';

  @override
  String get accountGuardIntro =>
      'The code is right. This account has a login passphrase, which a login on a new phone needs, too.';

  @override
  String get accountGuardLabel => 'Login passphrase';

  @override
  String get accountGuardForgot => 'Forgot the passphrase?';

  @override
  String accountGuardForgotText(String server) {
    return 'If another phone is still logged in to this account, open “Account and backup” under “Me” there: with a code you can change the passphrase or turn it off.\n\nIf you have no such phone, contact the operator of $server. Once they have made sure that it is you, they can turn the passphrase off. There is no automatic way.';
  }

  @override
  String get accountLogIn => 'Log in';

  @override
  String get accountErrorNotServerName =>
      'This is not a server name. Enter the name you got from the operator, such as chat.example.org, not the address of a web page.';

  @override
  String accountErrorServerUnreachable(String server) {
    return 'Cannot reach $server. Check the name, then your connection.';
  }

  @override
  String accountErrorServerUnsupported(String server) {
    return '$server is not a U社 server, or this app cannot use its version.';
  }

  @override
  String accountErrorServerMismatch(String server) {
    return '$server calls itself by another name, so the app went no further. Check the server name with the operator.';
  }

  @override
  String get accountErrorEmailInvalid =>
      'This is not a complete email address. Check it.';

  @override
  String get accountErrorPhoneInvalid =>
      'This number cannot get text messages. Write it with its country code, such as +86 138 0013 8000. Landlines do not work.';

  @override
  String accountErrorMethodDisabled(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': 'an email address',
      'phone': 'a phone number',
      'google': 'a Google account',
      'apple': 'an Apple account',
      'key': 'a key identity',
      'other': 'this',
    });
    return 'This server no longer takes logins with $_temp0. Go back and choose another way.';
  }

  @override
  String accountErrorNoSignUp(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': 'email address',
      'phone': 'phone number',
      'google': 'Google account',
      'apple': 'Apple account',
      'other': 'login',
    });
    return 'There is no account with this $_temp0 on this server, and it takes no new ones this way right now. Go back and choose another way, or another server.';
  }

  @override
  String accountErrorInviteRequired(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'phone': 'phone number',
      'other': 'email address',
    });
    return 'There is no account with this $_temp0 on this server yet, and a new one needs an invite code. Go back and enter it.';
  }

  @override
  String get accountErrorInviteInvalid =>
      'This invite code does not work: it is mistyped, expired or used up. If you have an account, leave it empty.';

  @override
  String get accountErrorTooManyCodes =>
      'Too many codes were sent. Try again later.';

  @override
  String accountErrorTooManyCodesWait(String wait) {
    return 'Too many codes were sent. Try again in $wait.';
  }

  @override
  String get accountErrorDelivery =>
      'The code could not be sent. Try again in a while, or go back and choose another way.';

  @override
  String get accountErrorCodeInvalid => 'That code is not right. Try again';

  @override
  String get accountErrorCodeExpired =>
      'This code cannot be used any more: it is too old, or was wrong too often. Send another one.';

  @override
  String get accountErrorGuardInvalid =>
      'That passphrase is not right. Try again';

  @override
  String accountErrorGuardWait(String wait) {
    return 'That passphrase is not right, and there were too many wrong ones. Try again in $wait. Until then not even the right one works.';
  }

  @override
  String get accountErrorDeleted =>
      'This account was deleted, or the operator of the server closed it. Nobody can log in to it any more.';

  @override
  String get accountErrorOtherAccount =>
      'That was the login of another account, and nothing changed on this phone. Log in to the account you had here.';

  @override
  String get accountArchiveHeading => 'Cannot open the messages on this phone';

  @override
  String get accountArchiveKeyMissing =>
      'The key that opens them is gone, most often because the files were copied from another phone. Nobody can open these any more. If you still have that other phone, the messages on it are fine.';

  @override
  String get accountArchiveDamaged => 'The file is damaged and cannot be read.';

  @override
  String get accountArchiveRepairable =>
      'A part of the file that holds your messages is damaged. Try to repair it first: everything that can still be read stays.';

  @override
  String get accountArchiveRepairFirst =>
      'If repairing does not help, log in with it: the account is yours as before, but the messages that cannot be opened are deleted from this phone. You then get back what a backup file or the server still has.';

  @override
  String get accountRepair => 'Repair your messages';

  @override
  String get accountRepairIntro =>
      'A part of the file that holds your messages on this phone is damaged, and the messages in there cannot be read any more. Repairing copies everything that can still be read into a new file, and the app goes on with that.';

  @override
  String get accountRepairLost => 'What cannot be read is lost';

  @override
  String get accountRepairLostText => 'The damaged messages do not come back.';

  @override
  String get accountRepairRests => 'The app pauses for some seconds';

  @override
  String accountRepairRestsText(String login) {
    String _temp0 = intl.Intl.selectLogic(login, {
      'here': 'No messages come or go meanwhile. What has not been sent yet goes out afterwards. With very many messages it takes longer.',
      'other': 'With very many messages it takes longer.',
    });
    return '$_temp0';
  }

  @override
  String get accountRepairLogIn => 'You may have to log in again';

  @override
  String accountRepairLogInText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'The key is still on this phone, so one tap is enough.',
      'other': 'This phone goes on with the keys it has. If you log in on another phone in between, you need your recovery key, your recovery password or a backup file to get them back.',
    });
    return '$_temp0';
  }

  @override
  String get accountRepairNoRecovery => 'Keep a recovery key first';

  @override
  String get accountRepairNoRecoveryText =>
      'This account has none yet. If the keys on this phone are damaged as well, you can only set up encryption anew without one, and everyone you chat with sees a warning.';

  @override
  String get accountRepairGo => 'Start';

  @override
  String get accountRepairing => 'Copying what can still be read';

  @override
  String get accountRepaired => 'Repaired';

  @override
  String get accountRepairedAll => 'All your messages are here.';

  @override
  String accountRepairedLost(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count messages are lost',
      one: '1 message is lost',
    );
    return '$_temp0. All others are here.';
  }

  @override
  String get accountRepairedSettings => 'Look at your settings';

  @override
  String get accountRepairedSettingsText =>
      'Some may be as they were at first, such as notifications and privacy.';

  @override
  String get accountRepairedLogIn =>
      'Once you have logged in, you go on with the messages that are here.';

  @override
  String get accountRepairSuspended =>
      'The system stopped it because you left the app. Nothing has changed. Try again, and stay in the app until it is done.';

  @override
  String get accountRepairNoSpace =>
      'This phone is out of storage, and nothing has changed. Repairing first writes a new file about as large as your messages are now. Free up some space and try again.';

  @override
  String get accountRepairNothing =>
      'Nothing of it can be read, so it cannot be repaired. Go back, and start over.';

  @override
  String get accountArchiveTooNew =>
      'A newer version of the app wrote them, and this version cannot open them. Update the app. Nothing was changed or deleted.';

  @override
  String get accountArchiveStartOver => 'Start over';

  @override
  String get accountArchiveStartOverHint =>
      'Starting over deletes these messages and the account’s data from this phone. Then you can log in again. With a backup file or a recovery key you can get your messages back after that.';

  @override
  String get accountArchiveStartOverTitle => 'Delete these messages?';

  @override
  String get accountArchiveStartOverKey =>
      'An account with a key identity needs its 12 words or its key file to log in again. Without either, the account is lost.';

  @override
  String get accountNewHeading => 'Your new account is ready';

  @override
  String get accountNewIntro =>
      'Nothing about your email address or phone number is in the account. Others cannot see what you signed up with.';

  @override
  String get accountNewUnexpected =>
      'Did you want to get into an account you had? Then you used another email address, phone number, Google or Apple account, or another server last time. You can log out under “Me” and log in again with the right one.';

  @override
  String get accountWithKey => 'Continue with a key identity';

  @override
  String get accountServiceGoogle => 'Google';

  @override
  String get accountServiceApple => 'Apple';

  @override
  String accountWithService(String service) {
    return 'Continue with $service';
  }

  @override
  String accountServiceIntro(String service) {
    return 'You log in with $service, and it tells the server who you are. The server keeps neither your email address nor your name, only a value computed from the account’s number that finds your account when you log in. $service learns that you logged in to U社.';
  }

  @override
  String accountServiceInBrowser(String service) {
    return 'Log in to $service in the browser. You come back here after that. If its page is closed or does not open, you can open it again or use another way.';
  }

  @override
  String get accountServiceOpenAgain => 'Open the login page again';

  @override
  String get accountServiceAskHeading => 'Log in to this account?';

  @override
  String get accountServiceAsk =>
      'If this is not the account you just logged in with, stop here: it would be somebody else’s account, and they could read whatever you write in it.';

  @override
  String accountServiceUnknown(String service) {
    return '$service did not say which account this is. If it turns out not to be yours once you are in, log out and try another way.';
  }

  @override
  String get accountServiceNotMine => 'Not my account';

  @override
  String accountServiceNoWay(String service) {
    return '$service login does not work on this phone. Please use another way.';
  }

  @override
  String accountErrorServiceFailed(String service) {
    return '$service did not let you in, or the login was cancelled. Try again, or go back and choose another way.';
  }

  @override
  String accountErrorServiceAnswer(String service) {
    return 'The server did not accept $service’s answer. Log in there once more. If that does not help, go back and choose another way.';
  }

  @override
  String get accountErrorServiceExpired =>
      'That took too long, and the login has expired. Please start again.';

  @override
  String accountErrorServiceInvite(String service) {
    return 'This $service account has not been used on this server yet. A new account needs an invite code: enter it and go on.';
  }

  @override
  String get accountServiceOtherWay => 'Use another way';

  @override
  String get accountServerKeeps => 'How long the server keeps messages';

  @override
  String get accountServerKeepsText =>
      'After that, this server deletes its copy. What is on your phone stays. When the other person is on another server, that server deletes its copy in its own time.';

  @override
  String get accountLinkWaits =>
      'After you log in or sign up, the link you opened comes up again.';

  @override
  String get accountReauthCode =>
      'A 6-digit code will be sent there, to show that it is you.';

  @override
  String accountErrorCodeInvalidLeft(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count tries',
      one: '1 try',
    );
    return 'That code is not right. $_temp0 left';
  }

  @override
  String accountReauthService(String service) {
    return 'Log in with $service once more, to show that it is you.';
  }

  @override
  String accountReauthServiceGo(String service) {
    return 'Verify with $service';
  }

  @override
  String accountReauthServiceInBrowser(String service) {
    return 'Log in to $service in the browser. You come back here after that. If its page is closed or does not open, you can open it again.';
  }

  @override
  String accountReauthServiceNoWay(String service) {
    return 'This phone cannot open the login page of $service. Install a browser, then try again.';
  }

  @override
  String accountErrorReauthFailed(String service) {
    return '$service did not let you in, or the login was cancelled. Try again.';
  }

  @override
  String accountErrorReauthAnswer(String service) {
    return 'The server did not accept $service’s answer. Log in there once more.';
  }

  @override
  String accountErrorReauthOther(String service) {
    return 'That is not the $service account that this account logs in with. Try another one.';
  }

  @override
  String accountErrorReauthOtherThan(String service, String email) {
    return 'That is not the $service account that this account logs in with. Log in there as $email.';
  }

  @override
  String get accountNoticeLoggedOut =>
      'You are logged out and can only read here';

  @override
  String get accountNoticeLogInAgain => 'Log in again to send and get messages';

  @override
  String get accountNoticeDeviceGone =>
      'No longer logged in on this phone. You can only read here';

  @override
  String get accountNoticeStopped =>
      'Most likely closed by the operator. You can only read here';

  @override
  String get accountNoticeGone =>
      'The account no longer exists. You can only read what is here';

  @override
  String get accountNoticeDeleted =>
      'The account is deleted. You can only read what is here';

  @override
  String get accountNoticeSuspended =>
      'The account is suspended. It gets messages, but cannot send';

  @override
  String get accountNoticeTakeoverEnded =>
      'The last login was not finished. You can only read here';

  @override
  String get accountNoNetwork => 'No network. Messages wait until it is back';

  @override
  String get accountServerSilent => 'Your server does not answer. Trying again';

  @override
  String get accountWrongDate =>
      'Cannot reach your server. Is the date of this phone right?';

  @override
  String get accountStorageFull =>
      'This phone is out of storage and gets no new messages';

  @override
  String get accountConnecting => 'Connecting to your server';

  @override
  String get accountLogInAgain => 'Log in again';

  @override
  String get accountLoggedOutHeading => 'You are logged out';

  @override
  String get accountLoggedOutText =>
      'Your messages are still on this phone, but only to read. Log in again to go on sending and getting them.';

  @override
  String get accountLogInAgainHeading => 'Log in once more';

  @override
  String get accountLogInAgainText =>
      'The operator of your server has made every phone log in again, or what this phone was logged in with is damaged, or was lost when your messages were repaired. Your messages are still here and go on once you have logged in. Do not delete the app: that would delete them.';

  @override
  String get accountDeviceGoneHeading => 'This phone is no longer logged in';

  @override
  String get accountDeviceGoneText =>
      'Most likely you logged in on another phone: an account is used on one phone at a time. Or somebody removed this phone, replaced the key or deleted the account, or the operator of the server closed it. The messages on this phone are still here to read.';

  @override
  String get accountDeviceGoneNotYou => 'Was none of that you?';

  @override
  String accountDeviceGoneNotYouText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'They have your 12 words or your key file, so replace the key afterwards.',
      'other': 'Afterwards change the password of your mailbox, Google or Apple account. If you log in with codes, set a login passphrase as well.',
    });
    return 'Then somebody is most likely in your account. Log in again here right away, which logs that phone out. $_temp0';
  }

  @override
  String get accountStoppedHeading => 'The account has most likely been closed';

  @override
  String get accountStoppedText =>
      'The operator of your server had suspended this account. Now the time to appeal is over, and the server no longer knows this phone. Most likely the operator has closed the account, which cannot be undone. Or the account has been logged in to on another phone. Log in again to find out. The messages on this phone are still here to read and to export.';

  @override
  String get accountStoppedStillIn => 'If you can still log in';

  @override
  String accountStoppedStillInText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'They have your 12 words or your key file, so replace the key right after logging in.',
      'other': 'Right after logging in, change the password of your mailbox, Google or Apple account. If you log in with codes, set a login passphrase as well.',
    });
    return 'Then the account has not been closed; it was logged in to on another phone. If that was not you, somebody is in your account. $_temp0';
  }

  @override
  String get accountGoneHeading => 'The account no longer exists';

  @override
  String get accountGoneText =>
      'It was deleted, or the operator of the server closed it. Nobody can log in to it or register it again. The messages that stayed on this phone are only there to read. If you do not want them any more, or to use another account, first remove this one from the phone.';

  @override
  String get accountDeletedHeading => 'The account is deleted';

  @override
  String get accountDeletedText =>
      'Nobody can log in to this account or register it again. The messages that stayed on this phone are only there to read. If you do not want them any more, or to use another account, first remove this one from the phone.';

  @override
  String get accountSuspendedHeading => 'The account is suspended';

  @override
  String get accountSuspendedText =>
      'The operator of your server has suspended this account. It still gets messages, but it cannot send any or join communities. Logging in again does not help.';

  @override
  String get accountSuspendedSince => 'Suspended since';

  @override
  String get accountSuspendedReason => 'Reason';

  @override
  String get accountSuspendedNoReason =>
      'The operator gave none. You can ask them.';

  @override
  String get accountAppeal => 'You can appeal';

  @override
  String accountAppealOfficial(String until) {
    return 'You have until $until. The account is not closed before that. Appeals go by email. The address and the possible reasons are on our website.';
  }

  @override
  String accountAppealOwn(String until) {
    return 'We do not run this server, so ask its operator. You have until $until.';
  }

  @override
  String get accountAppealKeep =>
      'Do not delete the account yourself meanwhile: an appeal cannot bring a deleted account back.';

  @override
  String get accountAppealOver => 'The time to appeal is over';

  @override
  String accountAppealOverText(String until) {
    return 'You had until $until. The operator can close the account now, and a closed account cannot be brought back. Your messages are on this phone, where you can still read and export them once the account is closed.';
  }

  @override
  String get accountAppealHow => 'Reasons and how to appeal';

  @override
  String get accountSuspensionOver =>
      'The suspension is over, and the account works as before';

  @override
  String get accountSuspendedNotNow =>
      'This changes your public profile on the server, by which your contacts know the new key. While the account is suspended, the server does not allow that. Come back once the suspension is over.';

  @override
  String get accountSuspendedWhy => 'Why the account is suspended';

  @override
  String get accountTakeoverEndedHeading => 'The last login was not finished';

  @override
  String get accountTakeoverEndedText =>
      'The account is still on the other phone, and nothing has changed there. This happens when the app was closed for too long, or the login was stopped on the other phone. The messages on this phone are still here to read.';

  @override
  String get accountLogInAgainMethod => 'How this account logs in';

  @override
  String get accountLogInAgainCode => '“Log in again” sends a code there.';

  @override
  String get accountLogInAgainStoredKey =>
      'The key is still on this phone, so you do not need the 12 words.';

  @override
  String get accountLogInAgainBackup =>
      'It takes your 12 words, the key file, or a backup file of this account.';

  @override
  String get accountLoginForgotten =>
      'This phone no longer knows how you logged in to this account. To go on with it, export your messages, remove the account from this phone, log in, and then import them.';

  @override
  String get accountLogInWithBackup => 'Log in with the 12 words or a key file';

  @override
  String get accountErrorGone =>
      'The server no longer has your account, so you cannot log in to it again. The messages on this phone are as they were, and you can still read them.';

  @override
  String accountErrorNotSameAccount(String service) {
    return 'That was not the same $service account as before, or the account it belonged to was deleted. Nothing has changed on this phone.';
  }

  @override
  String accountErrorWayClosed(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': 'an email address',
      'phone': 'a phone number',
      'google': 'a Google account',
      'apple': 'an Apple account',
      'other': 'this',
    });
    return 'This server no longer lets anyone log in with $_temp0, and your account has no other way. Ask the operator of the server.';
  }

  @override
  String get accountNoticeDamaged =>
      'Your message file is damaged and can be repaired';

  @override
  String get accountNoticeRepaired =>
      'Your messages are repaired, and some things are lost';

  @override
  String get accountNoticeKeyReplacement =>
      'Replacing the key. Encrypted messages wait until that is done';

  @override
  String get accountNoticeNotHeld =>
      'This phone cannot read encrypted messages yet';

  @override
  String get accountNoticeNoNotifications =>
      'No notifications of new messages while the app is closed';
}
