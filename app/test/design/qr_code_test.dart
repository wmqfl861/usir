// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:qr/qr.dart';
import 'package:usir_app/design/design.dart';

import '../support/in_app.dart';

/// A link as long as those of key identities.
final _data = 'https://usir.example/u#@k${'a' * 32}:usir.example/${'b' * 87}';

/// The colours of the code on the screen, one per logical pixel, and how
/// many of them are in a row.
Future<(ByteData, int)> _paint(WidgetTester tester, String data) async {
  final page = GlobalKey();
  await pumpInApp(
    tester,
    RepaintBoundary(
      key: page,
      child: Center(
        child: SizedBox.square(
          dimension: 250,
          child: QrCodeImage(data: data, semanticLabel: 'code'),
        ),
      ),
    ),
  );
  final boundary =
      page.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  return (await tester.runAsync(() async {
    final image = await boundary.toImage();
    final bytes = await image.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    );
    final width = image.width;
    image.dispose();
    return (bytes!, width);
  }))!;
}

void main() {
  testWidgets('every square is as the code has it, with a white margin', (
    tester,
  ) async {
    addTearDown(tester.view.reset);
    tester.view.devicePixelRatio = 1;
    final (pixels, width) = await _paint(tester, _data);
    final area = tester.getRect(find.byType(QrCodeImage));
    final code = QrImage(QrCode(payload: QrPayload.fromString(_data)));
    final side = (area.width / (code.moduleCount + 8)).floorToDouble();
    final start = (area.width - side * code.moduleCount) / 2;

    int colorAt(double x, double y) {
      final offset =
          4 * ((area.top + y).floor() * width + (area.left + x).floor());
      return pixels.getUint32(offset);
    }

    final wrong = [
      for (var row = -3; row < code.moduleCount + 3; row++)
        for (var column = -3; column < code.moduleCount + 3; column++)
          if (colorAt(
                start + side * (column + 0.5),
                start + side * (row + 0.5),
              ) !=
              (row >= 0 &&
                      row < code.moduleCount &&
                      column >= 0 &&
                      column < code.moduleCount &&
                      code.isDark(row, column)
                  ? 0x000000ff
                  : 0xffffffff))
            (row, column),
    ];
    expect(wrong, isEmpty);
  });

  testWidgets('follows its data and has a name for screen readers', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final (first, _) = await _paint(tester, 'one');
    final (second, _) = await _paint(tester, 'two');
    expect(
      first.buffer.asUint8List(),
      isNot(orderedEquals(second.buffer.asUint8List())),
    );
    expect(find.bySemanticsLabel('code'), findsOneWidget);
    semantics.dispose();
  });
}
