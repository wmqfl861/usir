// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'directory_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class DirectoryLocalizationsEn extends DirectoryLocalizations {
  DirectoryLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get directoryTitle => 'Public communities';

  @override
  String get directoryEntry => 'Find communities or paste a link';

  @override
  String get directoryField => 'Keywords, or a community’s link';

  @override
  String get directoryClear => 'Clear';

  @override
  String directorySearchFor(String text) {
    return 'Search for “$text”';
  }

  @override
  String get directoryTooLong => 'Too long: at most 100 characters.';

  @override
  String get directoryOpenLink => 'Open this link';

  @override
  String get directoryLinkStays =>
      'The directory does not get to see the link.';

  @override
  String get directoryAll => 'All';

  @override
  String directoryTag(String tag) {
    return 'Tag: $tag';
  }

  @override
  String get directoryTagOff => 'Stop looking for this tag';

  @override
  String get directoryJoined => 'Joined';

  @override
  String get directoryNone => 'Nothing found';

  @override
  String get directoryNoneText =>
      'Try other words or another interest. A community that is not public cannot be found here: open its link or scan its QR code.';

  @override
  String get directoryNotFinished => 'Not finished yet';

  @override
  String get directoryGoOn => 'Keep looking';

  @override
  String get directoryUnavailable =>
      'The directory of communities cannot be used now. It may be out of reach for a moment, or your server may not have one. If you have a community’s link, paste it above.';

  @override
  String get directoryTags => 'Tags';
}
