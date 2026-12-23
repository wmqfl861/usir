// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

/// How loud a voice is over the time, as a row of bars.
class Waveform extends StatelessWidget {
  const Waveform({
    super.key,
    required this.values,
    required this.ink,
    this.part = 1,
    this.rest,
    this.size = const Size(140, 28),
  });

  /// How loud it is, evenly spaced, each from 0 to 100.
  final List<int> values;

  /// The colour of the bars.
  final Color ink;

  /// How much of it has gone by, from 0 to 1.
  final double part;

  /// The colour of the bars that are still to come.
  final Color? rest;

  /// How large it is where there is room for that.
  final Size size;

  /// The most values that a voice message can have.
  static const _most = 100;

  /// The width of a bar and the space before the next one.
  static const step = 4.0;

  /// What a voice message says about its [loudness], measured many times: the
  /// loudest of each stretch, in at most 100 values.
  static Uint8List of(List<int> loudness) {
    final count = math.min(loudness.length, _most);
    final values = Uint8List(count);
    for (var index = 0; index < count; index++) {
      final start = index * loudness.length ~/ count;
      final end = (index + 1) * loudness.length ~/ count;
      for (var at = start; at < end; at++) {
        values[index] = math.max(values[index], loudness[at].clamp(0, 100));
      }
    }
    return values;
  }

  @override
  Widget build(BuildContext context) => CustomPaint(
    size: size,
    painter: _Bars(values, ink: ink, part: part, rest: rest ?? ink),
  );
}

class _Bars extends CustomPainter {
  const _Bars(
    this.values, {
    required this.ink,
    required this.part,
    required this.rest,
  });

  final List<int> values;
  final Color ink;
  final double part;
  final Color rest;

  static const _bar = 2.5;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..strokeWidth = _bar
      ..strokeCap = StrokeCap.round;
    final bars = size.width ~/ Waveform.step;
    for (var bar = 0; bar < bars; bar++) {
      final value = values.isEmpty ? 0 : values[bar * values.length ~/ bars];
      final height = math.max(
        1.0,
        math.min(value, 100) / 100 * (size.height - _bar),
      );
      final x = bar * Waveform.step + _bar / 2;
      paint.color = bar < (part * bars).round() ? ink : rest;
      canvas.drawLine(
        Offset(x, (size.height - height) / 2),
        Offset(x, (size.height + height) / 2),
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(_Bars old) =>
      old.ink != ink ||
      old.rest != rest ||
      old.part != part ||
      !listEquals(old.values, values);
}
