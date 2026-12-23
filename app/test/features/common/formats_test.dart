// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/features/common/common.dart';

import '../../support/in_app.dart';

/// A Wednesday.
final _now = DateTime(2026, 7, 1, 14, 30);

void main() {
  Future<List<String>> listTimes(
    WidgetTester tester,
    List<DateTime> times, {
    Locale locale = const Locale('zh'),
  }) => withClock(
    Clock.fixed(_now),
    () => withAppContext(
      tester,
      locale: locale,
      (context) => [for (final time in times) listTime(context, time)],
    ),
  );

  final times = [
    DateTime(2026, 7, 1, 9, 5),
    DateTime(2026, 6, 30, 23, 59),
    DateTime(2026, 6, 29, 8),
    DateTime(2026, 6, 25, 0, 1),
    DateTime(2026, 6, 24, 23, 59),
    DateTime(2025, 12, 31),
    // Another phone's clock can be ahead.
    DateTime(2026, 7, 2, 1),
  ];

  testWidgets('a list shows times as short as they can be', (tester) async {
    tester.platformDispatcher.alwaysUse24HourFormatTestValue = true;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    expect(await listTimes(tester, times), [
      '09:05',
      '昨天',
      '星期一',
      '星期四',
      '6月24日',
      '2025年12月31日',
      '7月2日',
    ]);
  });

  testWidgets('and in English on a phone with 12 hours', (tester) async {
    tester.platformDispatcher.alwaysUse24HourFormatTestValue = false;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final found = await listTimes(tester, times, locale: const Locale('en'));
    expect(
      // The space before AM is a narrow one that does not break.
      found.map((text) => text.replaceAll('\u202f', ' ')),
      [
        '9:05 AM',
        'Yesterday',
        'Monday',
        'Thursday',
        'Jun 24',
        'Dec 31, 2025',
        'Jul 2',
      ],
    );
  });

  testWidgets('a time in UTC is shown in the local zone', (tester) async {
    tester.platformDispatcher.alwaysUse24HourFormatTestValue = true;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    expect(await listTimes(tester, [times.first.toUtc()]), ['09:05']);
  });

  testWidgets('the time of day follows the phone', (tester) async {
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    for (final (hours24, expected) in [(true, '14:05'), (false, '2:05 PM')]) {
      tester.platformDispatcher.alwaysUse24HourFormatTestValue = hours24;
      // Setting it does not tell the widgets that are there already.
      tester.binding.handleMetricsChanged();
      final time = await withAppContext(
        tester,
        locale: const Locale('en'),
        (context) => timeOfDay(context, DateTime(2026, 7, 1, 14, 5).toUtc()),
      );
      expect(time.replaceAll('\u202f', ' '), expected);
    }
  });

  testWidgets('the full time has the date and the time', (tester) async {
    tester.platformDispatcher.alwaysUse24HourFormatTestValue = true;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    expect(
      await withAppContext(tester, (context) => fullTime(context, times.first)),
      '2026年7月1日 09:05',
    );
  });

  testWidgets('sizes have at most one digit after the point', (tester) async {
    final found = await withAppContext(
      tester,
      (context) => [
        for (final bytes in [
          0,
          1023,
          1024,
          1536,
          1024 * 1024 - 1,
          100 * 1024 * 1024,
          1288490189,
          3 * 1024 * 1024 * 1024 * 1024,
        ])
          byteSize(context, bytes),
      ],
    );
    expect(found, [
      '0 B',
      '1023 B',
      '1 KB',
      '1.5 KB',
      '1 MB',
      '100 MB',
      '1.2 GB',
      '3 TB',
    ]);
  });
}
