// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';

import 'content.dart';

/// Draws a view from a ridge in the morning, as large as [photoSize].
void drawView(Canvas canvas) {
  final all = Offset.zero & photoSize;
  Paint shade(List<Color> colours) => Paint()
    ..shader = ui.Gradient.linear(all.topCenter, all.bottomCenter, colours, [
      for (var i = 0; i < colours.length; i++) i / (colours.length - 1),
    ]);
  canvas
    ..drawRect(
      all,
      shade(const [Color(0xff6fa8d6), Color(0xfff6d9b8), Color(0xfffbeedd)]),
    )
    ..drawCircle(
      const Offset(860, 300),
      54,
      Paint()..color = const Color(0xfffff6df),
    );
  // From the farthest range to the slope below: where each begins, how high
  // its peaks are, and its colour.
  for (final (height, peaks, colour) in const [
    (430.0, [60, 150, 90, 190, 110, 170, 70], Color(0xffa9bfd4)),
    (520.0, [120, 60, 170, 80, 200, 90, 150], Color(0xff7f9fbb)),
    (620.0, [40, 160, 90, 210, 60, 130, 180], Color(0xff557a94)),
    (740.0, [230, 120, 60, 90, 40, 150, 260], Color(0xff2f5560)),
  ]) {
    final range = Path()..moveTo(0, photoSize.height);
    final step = photoSize.width / (peaks.length - 1);
    range.lineTo(0, height - peaks.first);
    for (var i = 1; i < peaks.length; i++) {
      final (from, to) = (height - peaks[i - 1], height - peaks[i]);
      range
        ..lineTo((i - 0.62) * step, (from + to) / 2 + 26)
        ..lineTo((i - 0.38) * step, (from + to) / 2 - 8)
        ..lineTo(i * step, to);
    }
    range
      ..lineTo(photoSize.width, photoSize.height)
      ..close();
    canvas
      ..drawPath(range, Paint()..color = colour)
      // Mist in the valley behind the next one.
      ..drawRect(
        Rect.fromLTRB(0, height - 40, photoSize.width, height + 110),
        Paint()
          ..shader = ui.Gradient.linear(
            Offset(0, height - 40),
            Offset(0, height + 110),
            [const Color(0x00ffffff), const Color(0x66fff4e6)],
          ),
      );
  }
}
