// SPDX-License-Identifier: AGPL-3.0-only

// What the tests share in which the user has another picture.

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/pictures/square_picture.dart';
import 'package:usir_app/shell/core_picture.dart';

import '../../support/fake_system.dart';
import '../../support/pictures.dart';
import '../../support/taps.dart';

export '../../support/fake_system.dart' show systemOf;
export '../../support/pictures.dart' show letPicturesLoad;

/// The addresses of two pictures that others see.
const seaside = 'mxc://usir.test/seaside';
const portrait = 'mxc://usir.test/portrait';

/// What is at these addresses: the sun over the sea, and somebody under a
/// tree. Not for `testWidgets`, but for `setUpAll`.
Future<Map<String, Uint8List>> pictures() async => {
  seaside: await _draw(const Color(0xfff2b56b), (canvas) {
    canvas
      ..drawCircle(
        const Offset(120, 70),
        26,
        Paint()..color = const Color(0xfffff3c4),
      )
      ..drawRect(
        const Rect.fromLTWH(0, 110, 200, 90),
        Paint()..color = const Color(0xff2f6f8f),
      );
  }),
  portrait: await _draw(const Color(0xffcfe3c0), (canvas) {
    canvas
      ..drawCircle(
        const Offset(100, 85),
        36,
        Paint()..color = const Color(0xffe8b98f),
      )
      ..drawOval(
        const Rect.fromLTWH(35, 130, 130, 120),
        Paint()..color = const Color(0xff7a4fa3),
      );
  }),
};

Future<Uint8List> _draw(Color ground, void Function(Canvas canvas) paint) =>
    pictureFile(200, 200, (canvas) {
      canvas.drawColor(ground, BlendMode.src);
      paint(canvas);
    });

final _cutting = find.byType(SquarePicturePage);

/// Whether the page is open on which the user cuts the picture.
bool isCutting() => _cutting.evaluate().isNotEmpty;

/// Whose picture that page takes it for, which decides on the shape there.
AvatarKind cuttingFor(WidgetTester tester) =>
    tester.widget<SquarePicturePage>(_cutting).kind;

/// Has the user choose [file] with the button below the picture, and then
/// [wish] where that asks what to do.
Future<void> choosePicture(
  WidgetTester tester,
  Uint8List file, {
  String? wish,
}) async {
  systemOf(tester).picture = file;
  await tapOn(tester, key('picture.change'));
  if (wish != null) await tapOn(tester, find.text(wish));
  await letPicturesLoad(tester, until: isCutting);
}

/// Has the user take what the page for cutting it proposes, which goes
/// through.
Future<void> usePicture(WidgetTester tester) async {
  await tester.tap(key('picture.use'));
  await letPicturesLoad(tester, until: () => !isCutting());
}

/// The addresses of the pictures on the screen, from the top.
List<String> picturesShown(WidgetTester tester) => [
  for (final image in tester.widgetList<Image>(find.byType(Image)))
    if (image.image case CorePicture(:final uri)) uri,
];
