// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'common_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class CommonLocalizationsEn extends CommonLocalizations {
  CommonLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get commonAppName => 'U社';

  @override
  String get commonLoading => 'Loading';

  @override
  String get commonRetry => 'Try again';

  @override
  String get commonNext => 'Next';

  @override
  String get commonDone => 'Done';

  @override
  String get commonCopied => 'Copied';

  @override
  String get commonShowSecret => 'Show';

  @override
  String get commonHideSecret => 'Hide';

  @override
  String commonStep(int step, int count) {
    return 'Step $step of $count';
  }

  @override
  String get commonYesterday => 'Yesterday';

  @override
  String commonWaitSeconds(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count seconds',
      one: '1 second',
    );
    return '$_temp0';
  }

  @override
  String commonWaitMinutes(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count minutes',
      one: '1 minute',
    );
    return '$_temp0';
  }

  @override
  String commonWaitHours(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count hours',
      one: '1 hour',
    );
    return '$_temp0';
  }

  @override
  String commonWaitDays(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count days',
      one: '1 day',
    );
    return '$_temp0';
  }

  @override
  String get commonErrorNetwork =>
      'Cannot reach the server. Check your connection and try again.';

  @override
  String get commonErrorCertificateDate =>
      'Cannot reach the server. Check the date and time of this phone. If they are right, the server’s certificate has expired: try again later.';

  @override
  String get commonErrorUnavailable =>
      'The server cannot do this right now. Try again later.';

  @override
  String commonErrorUnavailableWait(String wait) {
    return 'The server cannot do this right now. Try again in $wait.';
  }

  @override
  String get commonErrorRateLimited => 'Too many tries. Try again later.';

  @override
  String commonErrorRateLimitedWait(String wait) {
    return 'Too many tries. Try again in $wait.';
  }

  @override
  String get commonErrorUnauthorized =>
      'You are no longer logged in. Log in again.';

  @override
  String get commonErrorForbidden => 'This account cannot do that.';

  @override
  String get commonErrorSuspended =>
      'The operator of your server has suspended your account, so it cannot do that now.';

  @override
  String get commonErrorNotFound => 'Not found. It may have been deleted.';

  @override
  String get commonErrorConflict =>
      'This did not go through because something changed meanwhile. Check how things are now and try again.';

  @override
  String get commonErrorInvalidInput =>
      'Something you entered is not valid. Check it and try again.';

  @override
  String get commonErrorUnsupported =>
      'This version of the app cannot do that yet. Update the app and try again.';

  @override
  String get commonErrorCancelled => 'Cancelled.';

  @override
  String get commonErrorTimeout => 'This took too long. Try again.';

  @override
  String get commonErrorResting =>
      'This phone is not sending or receiving at the moment, so it cannot do this now. If your messages are on a new phone already, do it there. Otherwise try again in a moment.';

  @override
  String commonErrorInternal(String code) {
    return 'Something went wrong in the app. Try again. Error code: $code';
  }

  @override
  String get commonErrorStorageFull =>
      'Your phone is out of storage, and nothing was saved. Free up some space first.';

  @override
  String get commonErrorArchiveKeyMissing =>
      'There is a message history on this phone, but the key that opens it is gone, most often because the files were copied from another phone. Nothing was changed or deleted. You can get your messages back from a backup file or with your recovery key.';

  @override
  String get commonErrorArchiveUnreadable =>
      'Part of the message history on this phone cannot be read; the file may be damaged. The rest is unchanged.';

  @override
  String get commonErrorArchiveTooNew =>
      'The message history on this phone was written by a newer version of the app, and this version cannot open it. Update the app. Nothing was changed.';

  @override
  String get commonErrorArchiveBusy =>
      'The message history was in use, and nothing was saved. Try again.';

  @override
  String get commonErrorPhoneLocked =>
      'The phone was locked, so a key that is kept on it could not be read. Try again.';

  @override
  String get commonErrorSecretLost =>
      'A key that is kept on this phone is damaged, and trying again does not help. You can get your messages back from a backup file or with your recovery key.';

  @override
  String get commonErrorOtherServer =>
      'Their server does not answer right now. Try again in a while, and check that the account ID is right.';

  @override
  String get commonNoBrowser =>
      'No app on this phone opens web pages. Open this address on another device';

  @override
  String get commonOpenSettings => 'Open the phone’s settings';

  @override
  String get commonNoSettings =>
      'The settings did not open. Look for U社 in the phone’s settings.';

  @override
  String get commonErrorFileNotWritten =>
      'The file was not saved. Try again, or save it somewhere else.';

  @override
  String get commonOperatorWords => 'What the operator wrote to you';

  @override
  String get commonOperatorNeeds =>
      'No operator needs your 12 words, your key file, your recovery key or password, your login passphrase or a code. Do not give them to anybody who asks.';
}
