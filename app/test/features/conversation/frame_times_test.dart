// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/features/conversation/scroll_test/frame_times.dart';

import 'frames.dart';

void main() {
  test('a frame is late when one of its two halves takes too long', () {
    final times = FrameTimes([
      // Both together take longer than there is for one frame, but the two
      // threads work at the same time.
      frame(prepare: 12, draw: 12),
      frame(prepare: 17, draw: 2),
      frame(prepare: 2, draw: 17),
      frame(prepare: 2, draw: 2),
    ]);
    expect(times.count, 4);
    expect(times.late, 2);
    expect(times.lateShare, 0.5);
  });

  test('a frame that has to wait for its turn is late too', () {
    expect(FrameTimes([frame(wait: 15, prepare: 4)]).late, 1);
    expect(FrameTimes([frame(wait: 5, prepare: 4)]).late, 0);
  });

  test('says where the times lie', () {
    final spread = Spread([
      for (var value = 100; value >= 0; value--) value / 10,
    ]);
    expect(spread.median, 5);
    expect(spread.p90, 9);
    expect(spread.p99, 9.9);
    expect(spread.worst, 10);
  });

  test('has nothing to say about no frames', () {
    final times = FrameTimes(const []);
    expect(times.lateShare, 0);
    expect(times.draw.worst, 0);
  });

  group('the result', () {
    test('allows one late frame in a hundred', () {
      expect(result(frames: 200, late: 2).passed, isTrue);
      expect(result(frames: 200, late: 3).passed, isFalse);
    });

    test('does not pass without any frames', () {
      expect(result(frames: 0, late: 0).passed, isFalse);
    });

    test('is one line of numbers for a file', () {
      final line = result(frames: 200, late: 1).toLine(system: 'android');
      expect(line, isNot(contains('\n')));
      expect(jsonDecode(line), {
        'step': 'long_list',
        'ok': true,
        'ms': 240000,
        'ts': 1782887400000,
        'system': 'android',
        'build': 'debug',
        'messages': 10000,
        'frames': 200,
        'late': 1,
        'refresh_rate': 120,
        'prepare_ms': {'median': 3, 'p90': 3, 'p99': 3, 'worst': 24.5},
        'draw_ms': {'median': 4, 'p90': 4, 'p99': 4, 'worst': 4},
        'memory_mb': [210, 265, 240],
      });
    });
  });
}
