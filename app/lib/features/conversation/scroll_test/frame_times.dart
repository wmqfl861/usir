// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';
import 'dart:ui';

import 'package:flutter/foundation.dart';

/// How long the frames of some time took, in milliseconds.
///
/// A phone prepares a frame on one thread and draws it on another, while the
/// first one is at the next frame already. So a frame is late when either of
/// the two takes longer than the time there is for each.
@immutable
class FrameTimes {
  /// The times of [frames].
  factory FrameTimes(Iterable<FrameTiming> frames) {
    final prepare = <double>[];
    final draw = <double>[];
    var late = 0;
    for (final frame in frames) {
      // From the signal of the screen on: what the thread is still busy with
      // then makes the frame late as well.
      final prepared = _between(
        frame,
        FramePhase.vsyncStart,
        FramePhase.buildFinish,
      );
      final drawn = _between(
        frame,
        FramePhase.rasterStart,
        FramePhase.rasterFinish,
      );
      prepare.add(prepared);
      draw.add(drawn);
      if (prepared > budget || drawn > budget) late++;
    }
    return FrameTimes._(
      count: prepare.length,
      late: late,
      prepare: Spread(prepare),
      draw: Spread(draw),
    );
  }

  const FrameTimes._({
    required this.count,
    required this.late,
    required this.prepare,
    required this.draw,
  });

  /// The time for a frame at 60 frames a second.
  static const budget = 1000 / 60;

  /// How many frames there were.
  final int count;

  /// How many of them were late.
  final int late;

  /// What the late ones are of all, from 0 to 1.
  double get lateShare => count == 0 ? 0 : late / count;

  /// The time for building, laying out and recording a frame.
  final Spread prepare;

  /// The time for drawing it.
  final Spread draw;

  static double _between(FrameTiming frame, FramePhase from, FramePhase to) =>
      (frame.timestampInMicroseconds(to) -
          frame.timestampInMicroseconds(from)) /
      1000;
}

/// Where the values of a list lie.
@immutable
class Spread {
  factory Spread(Iterable<double> values) {
    final sorted = [...values]..sort();
    double at(double share) =>
        sorted.isEmpty ? 0 : sorted[((sorted.length - 1) * share).round()];
    return Spread._(at(0.5), at(0.9), at(0.99), at(1));
  }

  const Spread._(this.median, this.p90, this.p99, this.worst);

  final double median;
  final double p90;
  final double p99;
  final double worst;

  Map<String, Object> toJson() => {
    'median': _rounded(median),
    'p90': _rounded(p90),
    'p99': _rounded(p99),
    'worst': _rounded(worst),
  };

  static double _rounded(double value) => (value * 10).round() / 10;
}

/// What the test of the long list measured.
@immutable
class ScrollTestResult {
  const ScrollTestResult({
    required this.finishedAt,
    required this.messages,
    required this.duration,
    required this.frames,
    required this.refreshRate,
    required this.memoryBefore,
    required this.memoryMost,
    required this.memoryAfter,
  });

  /// How many of the frames may be late.
  static const limit = 0.01;

  final DateTime finishedAt;

  /// How many messages went by.
  final int messages;

  /// How long that took.
  final Duration duration;

  final FrameTimes frames;

  /// How many times a second the screen shows a new picture.
  final double refreshRate;

  /// The memory of the app, in bytes: before the first movement, the most
  /// there was, and at the end.
  final int memoryBefore;
  final int memoryMost;
  final int memoryAfter;

  bool get passed => frames.count > 0 && frames.lateShare <= limit;

  /// One line for a file, as `tests/e2e/wp1/mainland_probe.py` writes them.
  /// It has numbers only, and nothing about the phone or its user.
  String toLine({required String system}) => jsonEncode({
    'step': 'long_list',
    'ok': passed,
    'ms': duration.inMilliseconds,
    'ts': finishedAt.millisecondsSinceEpoch,
    'system': system,
    'build': kReleaseMode
        ? 'release'
        : kProfileMode
        ? 'profile'
        : 'debug',
    'messages': messages,
    'frames': frames.count,
    'late': frames.late,
    'refresh_rate': refreshRate.round(),
    'prepare_ms': frames.prepare.toJson(),
    'draw_ms': frames.draw.toJson(),
    'memory_mb': [
      for (final bytes in [memoryBefore, memoryMost, memoryAfter])
        bytes ~/ (1024 * 1024),
    ],
  });
}
