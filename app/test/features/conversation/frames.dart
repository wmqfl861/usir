// SPDX-License-Identifier: AGPL-3.0-only

// Frames that never were, for the test of the long list.

import 'dart:ui';

import 'package:usir_app/features/conversation/scroll_test/frame_times.dart';

/// A frame with its times in milliseconds.
FrameTiming frame({double wait = 0, double prepare = 3, double draw = 4}) {
  int at(double milliseconds) => (milliseconds * 1000).round();
  return FrameTiming(
    vsyncStart: 0,
    buildStart: at(wait),
    buildFinish: at(wait + prepare),
    rasterStart: at(wait + prepare),
    rasterFinish: at(wait + prepare + draw),
    rasterFinishWallTime: at(wait + prepare + draw),
  );
}

/// What the test of the long list may find on a phone.
ScrollTestResult result({required int frames, required int late}) =>
    ScrollTestResult(
      finishedAt: DateTime.utc(2026, 7, 1, 6, 30),
      messages: 10000,
      duration: const Duration(minutes: 4),
      frames: FrameTimes([
        for (var number = 0; number < frames; number++)
          number < late ? frame(prepare: 24.5) : frame(),
      ]),
      refreshRate: 120,
      memoryBefore: 210 * 1024 * 1024,
      memoryMost: 265 * 1024 * 1024,
      memoryAfter: 240 * 1024 * 1024,
    );
