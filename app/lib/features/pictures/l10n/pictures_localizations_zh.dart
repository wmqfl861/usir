// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'pictures_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class PicturesLocalizationsZh extends PicturesLocalizations {
  PicturesLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get picturesCut => '选取要显示的部分';

  @override
  String picturesCutText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'person': '拖动图片，或者放大，让圆圈里是你要的部分。',
      'other': '拖动图片，或者放大，让方框里是你要的部分。',
    });
    return '$_temp0';
  }

  @override
  String get picturesChosen => '选好的图片';

  @override
  String get picturesZoom => '放大';

  @override
  String get picturesUse => '用这张图片';

  @override
  String get picturesUnreadable => '这张图片打不开';

  @override
  String get picturesUnreadableText => '换一张试试，比如用手机拍的照片。';

  @override
  String get picturesTooLarge => '这张图片太大了';

  @override
  String get picturesTooLargeText => '换一张小一些的。';
}
