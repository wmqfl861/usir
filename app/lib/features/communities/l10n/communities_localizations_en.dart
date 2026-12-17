// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'communities_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class CommunitiesLocalizationsEn extends CommunitiesLocalizations {
  CommunitiesLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get communitiesTab => 'Communities';

  @override
  String get communitiesTitle => 'Communities';

  @override
  String get communitiesEmpty => 'You have not joined a community yet';
}
