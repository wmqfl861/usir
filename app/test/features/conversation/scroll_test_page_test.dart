// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/anchored_list.dart';
import 'package:usir_app/features/conversation/message_row.dart';
import 'package:usir_app/features/conversation/scroll_test/frame_times.dart';
import 'package:usir_app/features/conversation/scroll_test/scroll_test_page.dart';

import 'conversations.dart';
import 'frames.dart';

void main() {
  setUpGoldens();

  pageGolden('scroll_test', page: () => const ScrollTestPage());

  pageGolden(
    'scroll_test_passed',
    page: () => _reportPage(result(frames: 14400, late: 57)),
  );

  pageGolden(
    'scroll_test_failed',
    page: () => _reportPage(result(frames: 14400, late: 230)),
  );

  /// Lets the list scroll until the page has a result, and calls [look]
  /// every now and then.
  Future<void> scroll(WidgetTester tester, {void Function()? look}) async {
    // What the page does before and after it scrolls included.
    for (var pumps = 0; key('scrollTest.stop').evaluate().isNotEmpty; pumps++) {
      expect(pumps, lessThan(3000), reason: 'it never ends');
      // As far as a screen is high.
      await tester.pump(const Duration(milliseconds: 156));
      tester.platformDispatcher.onReportTimings?.call([frame()]);
      if (pumps % 50 == 0) {
        await _imagesArrive(tester);
        look?.call();
      }
    }
  }

  testWidgets('goes through ten thousand messages and keeps few of them', (
    tester,
  ) async {
    await pumpPage(tester, const ScrollTestPage());
    await tapOn(tester, key('scrollTest.start'));

    int count(Finder finder) => finder.evaluate().length;
    final messages = find.byType(TimelineRowView, skipOffstage: false);
    final elements = <int>[];
    await scroll(
      tester,
      look: () {
        if (count(find.byType(AnchoredList)) == 0) return;
        final ids = tester.widget<AnchoredList>(find.byType(AnchoredList)).ids;
        expect(ids.length, lessThanOrEqualTo(300));
        // What is on the screen and just beyond it.
        expect(count(messages), lessThan(40));
        elements.add(tester.allElements.length);
        final images = PaintingBinding.instance.imageCache;
        expect(
          images.currentSizeBytes,
          lessThanOrEqualTo(images.maximumSizeBytes),
        );
        expect(images.liveImageCount, lessThan(40));
      },
    );
    // It ends only at the first message.
    expect(key('scrollTest.passed'), findsOneWidget);
    // Then there was as much on the page as at the beginning.
    final part = elements.length ~/ 3;
    expect(
      elements.skip(2 * part).reduce(math.max),
      lessThan(1.5 * elements.take(part).reduce(math.max)),
    );
  });

  testWidgets('copies what it measured', (tester) async {
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      },
    );
    await pumpPage(tester, const ScrollTestPage(messages: 60));
    await tapOn(tester, key('scrollTest.start'));
    await scroll(tester);
    await tapOn(tester, key('scrollTest.copy'));
    final line = jsonDecode(copied.single) as Map<String, dynamic>;
    expect(line['ok'], isTrue);
    expect(line['messages'], 60);
    expect(line['frames'], isPositive);
    expect(line['ms'], isPositive);
  });

  testWidgets('measures once more', (tester) async {
    await pumpPage(tester, const ScrollTestPage(messages: 60));
    for (var run = 0; run < 2; run++) {
      await tapOn(tester, key('scrollTest.start'));
      expect(find.byType(ScrollTestReport), findsNothing);
      await scroll(tester);
      expect(find.byType(ScrollTestReport), findsOneWidget);
    }
  });

  testWidgets('has no result when it was stopped', (tester) async {
    await pumpPage(tester, const ScrollTestPage());
    await tapOn(tester, key('scrollTest.start'));
    await tester.pump(const Duration(seconds: 3));
    await tapOn(tester, key('scrollTest.stop'));
    expect(key('scrollTest.unfinished'), findsOneWidget);
    expect(key('scrollTest.start'), findsOneWidget);
  });

  testWidgets('has no result when another app came in between', (tester) async {
    await pumpPage(tester, const ScrollTestPage());
    await tapOn(tester, key('scrollTest.start'));
    await tester.pump(const Duration(seconds: 3));
    tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(tester);
    expect(key('scrollTest.unfinished'), findsOneWidget);
  });

  testWidgets('can be left while it runs', (tester) async {
    await pumpPage(tester, const ScrollTestPage());
    await tapOn(tester, key('scrollTest.start'));
    await tester.pump(const Duration(seconds: 3));
    await goBack(tester);
    expect(find.byType(ScrollTestPage), findsNothing);
  });
}

/// Lets the images that the list asked for arrive, which takes real time.
///
/// In that time the times of the frames that were really drawn arrive too.
/// They say how busy this computer is, so the page does not get them: it has
/// those of [frame] only.
Future<void> _imagesArrive(WidgetTester tester) => tester.runAsync(() async {
  final dispatcher = tester.platformDispatcher;
  final report = dispatcher.onReportTimings;
  dispatcher.onReportTimings = null;
  final images = PaintingBinding.instance.imageCache;
  for (var tries = 0; images.pendingImageCount > 0 && tries < 100; tries++) {
    await Future<void>.delayed(const Duration(milliseconds: 2));
  }
  dispatcher.onReportTimings = report;
});

Widget _reportPage(ScrollTestResult result) => UsirPage(
  title: '',
  children: [ScrollTestReport(result: result)],
);
