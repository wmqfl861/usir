// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'me_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class MeLocalizationsEn extends MeLocalizations {
  MeLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get meTab => 'Me';

  @override
  String get meTitle => 'Me';

  @override
  String get meSessionLoading => 'Reading the account state';

  @override
  String get meSignedOut => 'Not signed in';

  @override
  String meSignedIn(String userId) {
    return 'Signed in as $userId';
  }

  @override
  String get meTakeoverPending => 'Taking over, waiting for the old device';

  @override
  String get meReadOnly => 'Read-only: this device can no longer send';

  @override
  String get meArchiveUnavailable =>
      'The messages on this phone cannot be opened';

  @override
  String meCoreVersion(String version) {
    return 'Core library $version';
  }
}
