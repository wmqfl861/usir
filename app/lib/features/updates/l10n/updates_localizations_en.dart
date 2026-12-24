// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'updates_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class UpdatesLocalizationsEn extends UpdatesLocalizations {
  UpdatesLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get updatesTitle => 'Check for updates';

  @override
  String get updatesLooking => 'Looking for a new version on the website';

  @override
  String get updatesNone => 'You have the newest version';

  @override
  String get updatesNoneText =>
      'The app looks once a day and tells you when there is a new one.';

  @override
  String get updatesLookAgain => 'Look again';

  @override
  String get updatesNew => 'There is a new version';

  @override
  String get updatesHow =>
      'Your messages and settings stay. After the download, your phone asks whether you want to update. The first time, it also asks whether U社 may install apps.';

  @override
  String get updatesNotes => 'What is new';

  @override
  String updatesFacts(String version, String date, String size) {
    return 'Version $version, published on $date, $size';
  }

  @override
  String get updatesInstall => 'Download and install';

  @override
  String get updatesInstallNow => 'Install';

  @override
  String get updatesDownloading => 'Downloading';

  @override
  String updatesProgress(String done, String total) {
    return '$done of $total';
  }

  @override
  String get updatesStay =>
      'You can go to other pages meanwhile, but do not close the app. When the download is done, your phone asks whether you want to update.';

  @override
  String get updatesStop => 'Stop';

  @override
  String get updatesReady => 'Downloaded, but not installed yet';

  @override
  String get updatesReadyText =>
      'Tap “Install”, and your phone asks whether you want to update. If nothing happens, download the app from the website and install it yourself.';

  @override
  String get updatesWebsite => 'Open the download page';

  @override
  String get updatesTooOld => 'Update before you go on';

  @override
  String get updatesTooOldText =>
      'The version on this phone is too old. It may not be able to send or get messages, and it may have security problems that are fixed by now.';

  @override
  String get updatesLater => 'Later';

  @override
  String get updatesNotHere =>
      'The new version cannot be installed on this phone';

  @override
  String updatesNotHereText(String version, String android) {
    return 'Version $version needs Android $android or later. You can go on using the version that you have.';
  }

  @override
  String updatesStuckText(String version, String android, String page) {
    return 'Version $version needs Android $android or later, and the version on this phone is too old: it may not be able to send or get messages, and it may have security problems that are fixed by now. It is best to move to another phone. Before you do, open “$page” under “Me” to bring your messages along.';
  }

  @override
  String get updatesGoOn => 'Got it';

  @override
  String get updatesListRefused =>
      'The website gave wrong information about versions, so the app does not use it. Try again later.';

  @override
  String get updatesPackageRefused =>
      'What was downloaded is not the app that U社 published. It has been deleted, and nothing was installed. Try again later, and do not install the app from anywhere else.';

  @override
  String updatesStrip(String version) {
    return 'Version $version is here. You can update now';
  }

  @override
  String get updatesStripTooOld =>
      'This version is too old and may not get messages';

  @override
  String get updatesNewShort => 'New version';
}
