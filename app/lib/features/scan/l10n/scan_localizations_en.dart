// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'scan_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class ScanLocalizationsEn extends ScanLocalizations {
  ScanLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get scanTitle => 'Scan a QR code';

  @override
  String get scanHint =>
      'Scan the QR code of a person or a community, or paste their link.';

  @override
  String get scanPicture => 'Camera picture, looking for a QR code';

  @override
  String get scanNotAllowedTitle => 'U社 can’t use the camera yet';

  @override
  String get scanNotAllowedText =>
      'Scanning needs the camera. Allow it in the phone’s settings. The picture is only used to find QR codes: it is not kept or sent to anyone.';

  @override
  String get scanOpenSettings => 'Open the phone’s settings';

  @override
  String get scanNoSettings =>
      'The settings didn’t open. Look for U社 in the phone’s settings.';

  @override
  String get scanBusyTitle => 'The camera didn’t start';

  @override
  String get scanBusyText =>
      'Another app may be using it. Close that app and try again.';

  @override
  String get scanMissingTitle => 'This phone has no camera that works here';

  @override
  String get scanMissingText =>
      'Ask for the link instead. You can open it or paste it.';

  @override
  String get scanPaste => 'Paste a link';

  @override
  String get scanNothingToPaste => 'There’s no text on the clipboard';

  @override
  String scanUnknownTitle(String from) {
    String _temp0 = intl.Intl.selectLogic(from, {
      'code': 'This isn’t a U社 QR code',
      'other': 'This isn’t a U社 link',
    });
    return '$_temp0';
  }

  @override
  String get scanUnknownText =>
      'You can open QR codes and links of people and communities here, and web addresses.';

  @override
  String scanMalformedTitle(String from) {
    String _temp0 = intl.Intl.selectLogic(from, {
      'code': 'This QR code isn’t complete',
      'other': 'This link isn’t complete',
    });
    return '$_temp0';
  }

  @override
  String get scanMalformedText =>
      'Ask for it again: they can open their QR code or copy their link in U社.';

  @override
  String get scanMigrationTitle => 'This QR code is for moving to a new phone';

  @override
  String get scanMigrationText =>
      'Scan it on the old phone, on the page for moving.';

  @override
  String get scanWebTitle => 'Open this web page?';

  @override
  String get scanWebText => 'Check that this is the site you want to go to.';

  @override
  String get scanWebOpen => 'Open the page';

  @override
  String get scanCommunityTitle => 'This is a community';
}
