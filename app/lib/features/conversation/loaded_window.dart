// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/list_changes.dart';
import 'anchored_list.dart';
import 'conversation_host.dart';
import 'timeline.dart';

/// The messages around one place of a conversation: a [MessageWindow] of the
/// core library, kept up to date, which brings more of them before the user
/// gets to its ends.
class LoadedWindow extends ChangeNotifier implements ShownMessages {
  LoadedWindow(this._window) : _place = _window.place() {
    _items = _window.items().listen(_takeItems);
    _edges = _window.edges().listen(_takeEdges);
  }

  final MessageWindow _window;
  late final StreamSubscription<List<TimelineDiff>> _items;
  late final StreamSubscription<WindowEdges> _edges;
  final _ready = Completer<void>();

  /// How many more items there have to be beyond the screen before the next
  /// ones are fetched: enough for the time that takes, and so few that what
  /// the window drops at the other end is not fetched again at once.
  static const _reserve = 60;

  /// How far beyond the screen a gap is filled.
  static const _nearby = 20;

  /// What is on the screen while there are no [rows].
  static const _nothing = SeenItems(first: 0, last: -1, atEnd: true);

  /// Where the user starts to read, as the core library calls it.
  WindowPlace get place => _place;
  WindowPlace _place;

  /// The [TimelineRow.id] of where the user starts to read; `null` for the
  /// end.
  String? get start => _start;
  String? _start;

  /// Whether messages are on their way that go to [start], or below it.
  bool get startWaits {
    final start = _ids.indexOf(_start ?? '');
    return start >= 0 && _firstWaiting(start, _rows.length) < _rows.length;
  }

  /// The rows for the items, the oldest first. A new list after every
  /// change.
  List<TimelineRow> get rows => _rows;
  List<TimelineRow> _rows = const [];

  /// The [TimelineRow.id] of [rows]. The same list as long as none comes or
  /// goes.
  List<String> get ids => _ids;
  List<String> _ids = const [];

  /// What lies beyond the first and the last item.
  WindowEdge get older => _beyond?.older ?? const WindowEdge.loading();
  WindowEdge get newer => _beyond?.newer ?? const WindowEdge.loading();
  WindowEdges? _beyond;

  /// Whether the last item is the latest of the conversation.
  bool get complete => newer is WindowEdge_End;

  /// Completes when the first items are here.
  Future<void> get ready => _ready.future;

  final List<TimelineItem> _all = [];

  /// What is on the screen, as indexes of [rows]; `null` while nobody knows.
  SeenItems? _seen;

  /// What was asked for and has not been answered.
  final Set<String> _asked = {};
  bool _disposed = false;

  /// [seen] of [rows] are on the screen now. Fetches what comes next.
  void look(SeenItems seen) {
    _seen = seen;
    _fetchAhead();
  }

  /// The latest message among [rows] that the user has seen: the lowest one
  /// on the screen, or the last one before others that are on their way to
  /// the screen. When a message counts as read, everything before it does,
  /// and nobody has seen those yet.
  MessageView? get lastSeen {
    final seen = _seen;
    if (seen == null) return null;
    final end = _firstWaiting(seen.first, seen.last + 1);
    for (final row in _rows.sublist(0, end).reversed) {
      if (row.item case TimelineItem_Message(:final message)) return message;
    }
    return null;
  }

  /// The latest message in the window; `null` when there is none.
  MessageView? get last {
    for (final item in _all.reversed) {
      if (item case TimelineItem_Message(:final message)) return message;
    }
    return null;
  }

  @override
  MessageView? message(String messageId) {
    for (final item in _all) {
      if (item case TimelineItem_Message(:final message)
          when message.messageId == messageId) {
        return message;
      }
    }
    return null;
  }

  /// The message right after [messageId], if both are in the window.
  MessageView? after(String messageId) {
    var found = false;
    for (final item in _all) {
      if (item case TimelineItem_Message(:final message)) {
        if (found) return message;
        found = message.messageId == messageId;
      } else if (found && item is TimelineItem_Gap) {
        return null;
      }
    }
    return null;
  }

  /// Fetches the items before the first one.
  void loadOlder() => unawaited(_ask('older', _window.loadOlder));

  /// Fetches the items after the last one.
  void loadNewer() => unawaited(_ask('newer', _window.loadNewer));

  /// Fetches what is missing at a gap.
  void fillGap(String gapId) =>
      unawaited(_ask('gap:$gapId', () => _window.fillGap(gapId: gapId)));

  Future<void> _ask(String what, Future<void> Function() ask) async {
    if (_disposed || !_asked.add(what)) return;
    try {
      await ask();
    } finally {
      _asked.remove(what);
    }
    // There may be more although nothing came that shows.
    _fetchAhead();
  }

  void _fetchAhead() {
    // Without any rows there is no list that says what is on the screen.
    final seen = _rows.isEmpty ? _nothing : _seen;
    if (seen == null) return;
    if (seen.first < _reserve && older is WindowEdge_More) loadOlder();
    if (_rows.length - seen.last <= _reserve && newer is WindowEdge_More) {
      loadNewer();
    }
    for (
      var index = seen.first - _nearby;
      index <= seen.last + _nearby;
      index++
    ) {
      if (index < 0 || index >= _rows.length) continue;
      if (_rows[index].item case TimelineItem_Gap(
        :final id,
        state: GapState_Open(),
      )) {
        fillGap(id);
      }
    }
  }

  void _takeItems(List<TimelineDiff> batch) {
    for (final change in batch) {
      applyTimelineChange(_all, change);
    }
    _place = _window.place();
    _setRows();
    if (!_ready.isCompleted) _ready.complete();
    _fetchAhead();
  }

  void _takeEdges(WindowEdges edges) {
    _beyond = edges;
    _setRows();
    _fetchAhead();
  }

  void _setRows() {
    _rows = timelineRows(
      _all,
      firstUnread: place.firstUnread,
      complete: complete,
      now: clock.now(),
    );
    // The place can be ahead of the items for a moment.
    for (final row in _rows) {
      if (isPlace(row.item, _place.messageId)) _start = row.id;
    }
    final ids = [for (final row in _rows) row.id];
    if (!listEquals(ids, _ids)) {
      _ids = ids;
      // The list says what is on the screen now once it is laid out.
      _seen = null;
    }
    notifyListeners();
  }

  /// The first of [rows] from [start] on at which messages are on their way,
  /// or will be once the user gets near it; [end] when there is none before.
  int _firstWaiting(int start, int end) {
    for (var index = start; index < end; index++) {
      final row = _rows[index];
      final waits = switch (row.item) {
        TimelineItem_Gap(:final state) => state is! GapState_Failed,
        // What is new may begin before the first message that is here.
        _ => index == 0 && row.beginsNew && _olderComes,
      };
      if (waits) return index;
    }
    return end;
  }

  bool get _olderComes => switch (older) {
    WindowEdge_More() || WindowEdge_Loading() => true,
    WindowEdge_Failed() || WindowEdge_End() => false,
  };

  @override
  void dispose() {
    _disposed = true;
    _items.cancel();
    _edges.cancel();
    _window.dispose();
    super.dispose();
  }
}
