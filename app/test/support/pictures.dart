// SPDX-License-Identifier: AGPL-3.0-only

// Pictures that tests draw, and what is in those that the app makes.

import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'core_harness.dart';
import 'page_goldens.dart';

/// A PNG file with what [paint] draws. Needs `tester.runAsync` in a test.
Future<Uint8List> pictureFile(
  int width,
  int height,
  void Function(Canvas canvas) paint,
) async {
  final picture = await _draw(width, height, paint);
  final file = await picture.toByteData(format: ui.ImageByteFormat.png);
  picture.dispose();
  return Uint8List.sublistView(file!);
}

/// The same with nothing but [color].
Future<Uint8List> plainPicture(
  WidgetTester tester,
  Color color, {
  int width = 600,
  int height = 400,
}) async {
  final file = await tester.runAsync(
    () => pictureFile(
      width,
      height,
      (canvas) => canvas.drawColor(color, BlendMode.src),
    ),
  );
  return file!;
}

Future<ui.Image> _draw(
  int width,
  int height,
  void Function(Canvas canvas) paint,
) async {
  final recorder = ui.PictureRecorder();
  paint(Canvas(recorder));
  final drawing = recorder.endRecording();
  final picture = await drawing.toImage(width, height);
  drawing.dispose();
  return picture;
}

/// Hills under the sun, for the pictures of pages that show a photo.
Future<ui.Image> drawLandscape() => _draw(600, 400, (canvas) {
  const width = 600.0, height = 400.0;
  Path hill(double left, double top, double right) => Path()
    ..moveTo(0, left)
    ..quadraticBezierTo(width / 2, top, width, right)
    ..lineTo(width, height)
    ..lineTo(0, height)
    ..close();
  canvas
    ..drawColor(const Color(0xff8fc7e8), BlendMode.src)
    ..drawCircle(
      const Offset(400, 110),
      50,
      Paint()..color = const Color(0xfffff3c4),
    )
    ..drawPath(hill(300, 120, 320), Paint()..color = const Color(0xff5f9e6e))
    ..drawPath(hill(380, 260, 280), Paint()..color = const Color(0xff3d7a4f));
});

/// Lets pictures load and be written, which the engine does outside of the
/// time that the test makes, until [until] is true.
Future<void> letPicturesLoad(
  WidgetTester tester, {
  required bool Function() until,
}) async {
  const step = Duration(milliseconds: 10);
  for (var i = 0; i < 200 && !until(); i++) {
    await tester.runAsync(() => Future<void>.delayed(step));
    await tester.pump(step);
  }
  expect(until(), isTrue, reason: 'the engine is not done with the picture');
  await settle(tester);
}

/// Waits for the picture on [place], which the core library has cut and written
/// anew, and sees that it is of this [color] in its middle.
Future<void> seePicture(
  WidgetTester tester, {
  required Finder on,
  required Color color,
}) async {
  // Without a picture there is only a letter.
  final shown = find.descendant(of: on, matching: find.byType(RawImage));
  await pumpUntilFound(tester, shown);
  final picture = tester.widget<RawImage>(shown).image!.clone();
  final data = (await tester.runAsync(() => PictureData.ofImage(picture)))!;
  final Size(:width, :height) = data.size;
  expect(
    data.at(width ~/ 2, height ~/ 2),
    // It is a JPEG file.
    isSameColorAs(color, threshold: 0.03),
  );
}

/// The size and the colours of a picture.
class PictureData {
  PictureData._(this.size, this._pixels);

  /// Reads [file]. Needs `tester.runAsync` in a test.
  static Future<PictureData> of(Uint8List file) async {
    final codec = await ui.instantiateImageCodec(file);
    final picture = (await codec.getNextFrame()).image;
    codec.dispose();
    return ofImage(picture);
  }

  /// Reads [picture] and disposes of it. Needs `tester.runAsync` in a test.
  static Future<PictureData> ofImage(ui.Image picture) async {
    final size = Size(picture.width.toDouble(), picture.height.toDouble());
    final pixels = await picture.toByteData();
    picture.dispose();
    return PictureData._(size, pixels!);
  }

  /// How many pixels it has.
  final Size size;

  final ByteData _pixels;

  /// The colour of the pixel at [x] and [y].
  Color at(int x, int y) {
    final rgba = _pixels.getUint32((y * size.width.toInt() + x) * 4);
    return Color(rgba >> 8 | (rgba & 0xff) << 24);
  }
}
