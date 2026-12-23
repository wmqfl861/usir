// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'pictures_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class PicturesLocalizationsEn extends PicturesLocalizations {
  PicturesLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get picturesCut => 'Choose what shows';

  @override
  String picturesCutText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'person':
          'Move the picture or zoom in until the circle has what you want.',
      'other':
          'Move the picture or zoom in until the square has what you want.',
    });
    return '$_temp0';
  }

  @override
  String get picturesChosen => 'The picture you chose';

  @override
  String get picturesZoom => 'Zoom';

  @override
  String get picturesUse => 'Use this picture';

  @override
  String get picturesUnreadable => 'This picture does not open';

  @override
  String get picturesUnreadableText =>
      'Try another one, such as a photo taken with this phone.';

  @override
  String get picturesTooLarge => 'This picture is too large';

  @override
  String get picturesTooLargeText => 'Choose a smaller one.';
}
