// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core_api/demo/demo_conversations.dart';
import '../../../core_api/generated/api/conversation.dart';
import '../../../core_api/mock/mock_conversation.dart';
import '../../../design/design.dart';
import '../../common/common.dart';
import '../anchored_list.dart';
import '../conversation_view.dart';
import '../l10n/conversation_localizations.dart';
import 'frame_times.dart';

/// Scrolls through a conversation of [messages] messages by itself, and says
/// how long the frames took: at most one in a hundred may be late on a phone
/// of the middle class.
///
/// It is for builds for testers. The app itself has no way here, so nothing
/// of this page and its invented messages gets into it.
class ScrollTestPage extends StatefulWidget {
  const ScrollTestPage({super.key, this.messages = 10000});

  final int messages;

  /// How fast the list goes, in logical pixels per second: about as fast as
  /// a flick of the thumb makes it on average.
  static const speed = 5000.0;

  @override
  State<ScrollTestPage> createState() => _ScrollTestPageState();
}

class _ScrollTestPageState extends State<ScrollTestPage> {
  /// Counts the runs; each has a list of its own.
  int _run = 0;
  bool _running = false;
  ScrollTestResult? _result;
  final _loaded = ValueNotifier(0);

  @override
  void dispose() {
    _loaded.dispose();
    super.dispose();
  }

  void _start() => setState(() {
    _run++;
    _running = true;
    _result = null;
    _loaded.value = 0;
  });

  void _finish(ScrollTestResult? result) => setState(() {
    _running = false;
    _result = result;
  });

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    if (!_running) {
      return UsirPage(
        title: texts.conversationScrollTest,
        children: [
          if (_result case final result?)
            ScrollTestReport(result: result)
          else if (_run > 0)
            NoticeCard(
              key: const Key('scrollTest.unfinished'),
              tone: Tone.warning,
              title: texts.conversationScrollTestUnfinished,
              text: texts.conversationScrollTestUnfinishedText,
            ),
          if (_run == 0)
            Text(
              texts.conversationScrollTestText(
                _number(context, widget.messages),
                // A message is about 120 pixels high.
                (widget.messages * 120 / ScrollTestPage.speed / 60).ceil(),
              ),
            ),
          Text(texts.conversationScrollTestBefore),
          if (kDebugMode)
            NoticeCard(
              tone: Tone.warning,
              text: texts.conversationScrollTestDebug,
            ),
          UsirButton(
            key: const Key('scrollTest.start'),
            label: _run == 0
                ? texts.conversationScrollTestStart
                : texts.conversationScrollTestAgain,
            rank: _run == 0 ? ButtonRank.primary : ButtonRank.secondary,
            onPressed: _start,
          ),
        ],
      );
    }
    return UsirPage.custom(
      title: texts.conversationScrollTest,
      actions: [
        IconButton(
          key: const Key('scrollTest.stop'),
          tooltip: texts.conversationScrollTestStop,
          icon: const Icon(Icons.stop),
          onPressed: () => _finish(null),
        ),
      ],
      banner: ValueListenableBuilder(
        valueListenable: _loaded,
        builder: (context, loaded, _) => LinearProgressIndicator(
          value: loaded / widget.messages,
          minHeight: 2,
        ),
      ),
      body: _Run(
        key: ValueKey(_run),
        messages: widget.messages,
        loaded: _loaded,
        onDone: _finish,
      ),
    );
  }
}

String _number(BuildContext context, int number) =>
    NumberFormat.decimalPattern(Localizations.localeOf(context).languageCode)
        .format(number);

/// One time through the messages.
class _Run extends StatefulWidget {
  const _Run({
    super.key,
    required this.messages,
    required this.loaded,
    required this.onDone,
  });

  final int messages;

  /// Takes how many of the messages the list has had.
  final ValueNotifier<int> loaded;

  /// Takes the result; `null` when it was interrupted.
  final ValueChanged<ScrollTestResult?> onDone;

  @override
  State<_Run> createState() => _RunState();
}

class _RunState extends State<_Run> with SingleTickerProviderStateMixin {
  late final MockConversation _conversation = demoLongConversation(
    length: widget.messages,
  );
  late final Ticker _ticker = createTicker(_move);
  late final AppLifecycleListener _lifecycle;
  StreamSubscription<List<TimelineDiff>>? _items;

  /// The list, once it is there, and the finger on it.
  ScrollPosition? _position;
  Drag? _finger;
  Timer? _pause;

  final List<FrameTiming> _frames = [];

  /// How long the list has been moving.
  Duration _moved = Duration.zero;
  late int _memoryBefore;
  int _memoryMost = 0;

  /// Before the first movement and after the last one nothing happens for a
  /// while: the frames are reported late, about once a second.
  static const _stillness = Duration(milliseconds: 1500);

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onInactive: () => widget.onDone(null));
    SchedulerBinding.instance.addTimingsCallback(_frames.addAll);
  }

  @override
  void dispose() {
    SchedulerBinding.instance.removeTimingsCallback(_frames.addAll);
    _lifecycle.dispose();
    _pause?.cancel();
    _items?.cancel();
    _ticker.dispose();
    super.dispose();
  }

  /// The messages are on the screen: the movement begins in a moment.
  bool _found(ScrollMetricsNotification notification) {
    final context = notification.context;
    if (_position != null ||
        context.findAncestorWidgetOfExactType<AnchoredList>() == null) {
      return false;
    }
    _position = Scrollable.of(context).position;
    _items = _conversation.windows.single.items().listen(_count);
    _pause = Timer(_stillness, _begin);
    return false;
  }

  void _count(List<TimelineDiff> changes) {
    var loaded = widget.loaded.value;
    for (final change in changes) {
      loaded = switch (change) {
        TimelineDiff_Reset(:final items) => items.length,
        TimelineDiff_Insert() => loaded + 1,
        _ => loaded,
      };
    }
    widget.loaded.value = loaded;
    _memoryMost = math.max(_memoryMost, ProcessInfo.currentRss);
  }

  void _begin() {
    _frames.clear();
    _memoryBefore = _memoryMost = ProcessInfo.currentRss;
    _ticker.start();
  }

  /// Moves on by what the finger does in the time since the last frame.
  void _move(Duration elapsed) {
    final position = _position!;
    if (widget.loaded.value >= widget.messages && position.extentAfter < 1) {
      _ticker.stop();
      _finger?.end(DragEndDetails(primaryVelocity: 0));
      _pause = Timer(_stillness, _end);
      return;
    }
    final distance =
        ScrollTestPage.speed *
        (elapsed - _moved).inMicroseconds /
        Duration.microsecondsPerSecond;
    _moved = elapsed;
    (_finger ??= position.drag(DragStartDetails(), _letGo)).update(
      DragUpdateDetails(
        globalPosition: Offset.zero,
        delta: Offset(0, distance),
        primaryDelta: distance,
      ),
    );
  }

  void _letGo() => _finger = null;

  void _end() {
    final after = ProcessInfo.currentRss;
    widget.onDone(
      ScrollTestResult(
        finishedAt: clock.now(),
        messages: widget.messages,
        duration: _moved,
        frames: FrameTimes(_frames),
        refreshRate: View.of(context).display.refreshRate,
        memoryBefore: _memoryBefore,
        memoryMost: math.max(_memoryMost, after),
        memoryAfter: after,
      ),
    );
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollMetricsNotification>(
        onNotification: _found,
        // Another finger would be in the way.
        child: IgnorePointer(
          child: ConversationView(
            id: _conversation.id,
            open: (core) async => _conversation,
            start: const WindowStart.latest(),
          ),
        ),
      );
}

/// What a run measured, and a button that copies it for the report.
class ScrollTestReport extends StatelessWidget {
  const ScrollTestReport({super.key, required this.result});

  final ScrollTestResult result;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final language = Localizations.localeOf(context).languageCode;
    final percent = NumberFormat.decimalPercentPattern(
      locale: language,
      decimalDigits: 2,
    );
    final milliseconds = NumberFormat('0.0', language);
    final share = percent.format(result.frames.lateShare);
    final limit = NumberFormat.percentPattern(language)
        .format(ScrollTestResult.limit);
    String spread(Spread spread) => texts.conversationScrollTestSpread(
      milliseconds.format(spread.median),
      milliseconds.format(spread.p99),
      milliseconds.format(spread.worst),
    );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.l,
      children: [
        if (result.passed)
          NoticeCard(
            key: const Key('scrollTest.passed'),
            tone: Tone.success,
            title: texts.conversationScrollTestPassed,
            text: texts.conversationScrollTestPassedText(share, limit),
          )
        else
          NoticeCard(
            key: const Key('scrollTest.failed'),
            tone: Tone.danger,
            title: texts.conversationScrollTestFailed,
            text: texts.conversationScrollTestFailedText(share, limit),
          ),
        Section(
          children: [
            SectionRow(
              title: texts.conversationScrollTestFrames,
              value: _number(context, result.frames.count),
            ),
            SectionRow(
              title: texts.conversationScrollTestLate(
                milliseconds.format(FrameTimes.budget),
              ),
              value: _number(context, result.frames.late),
            ),
            SectionRow(
              title: texts.conversationScrollTestPrepare,
              subtitle: spread(result.frames.prepare),
            ),
            SectionRow(
              title: texts.conversationScrollTestDraw,
              subtitle: spread(result.frames.draw),
            ),
            SectionRow(
              title: texts.conversationScrollTestScreen,
              value: texts.conversationScrollTestHertz(
                result.refreshRate.round(),
              ),
            ),
            SectionRow(
              title: texts.conversationScrollTestTime,
              value: texts.conversationScrollTestSeconds(
                result.duration.inSeconds,
              ),
            ),
            SectionRow(
              title: texts.conversationScrollTestMemory,
              subtitle: texts.conversationScrollTestMemoryText(
                byteSize(context, result.memoryBefore),
                byteSize(context, result.memoryMost),
                byteSize(context, result.memoryAfter),
              ),
            ),
          ],
        ),
        UsirButton(
          key: const Key('scrollTest.copy'),
          label: texts.conversationScrollTestCopy,
          onPressed: () => copyText(
            context,
            result.toLine(system: Platform.operatingSystem),
          ),
        ),
      ],
    );
  }
}
