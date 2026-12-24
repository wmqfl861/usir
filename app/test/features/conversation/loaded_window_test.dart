// SPDX-License-Identifier: AGPL-3.0-only

// What a window of a conversation asks for by itself. The core library says
// that there is more, and waits until the app wants it.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/conversation/anchored_list.dart';
import 'package:usir_app/features/conversation/loaded_window.dart';

import 'conversations.dart';

const _more = WindowEdge.more();
const _end = WindowEdge.end();

/// What the user reads without having scrolled.
const _top = SeenItems(first: 0, last: 2, atEnd: true);

const _failed = WindowEdge.failed(error: MockErrors.offline);

void main() {
  test('with nothing to show, goes on until there is something', () async {
    final window = _Window(older: _more, newer: _end);
    final loaded = await _load(window);
    expect(window.asked, ['older']);

    // As far as the server went, there was nothing to show.
    await window.answer('older', older: _more);
    expect(window.asked, ['older', 'older']);
    await window.answer('older', older: _more);
    expect(window.asked, ['older', 'older', 'older']);

    await window.answer('older', older: _end);
    expect(window.asked, ['older', 'older', 'older']);
    expect(loaded.older, _end);
  });

  test('with nothing to show, asks for what is newer, too', () async {
    final window = _Window(older: _end, newer: _more);
    await _load(window);
    expect(window.asked, ['newer']);

    await window.answer('newer', newer: _more);
    expect(window.asked, ['newer', 'newer']);
    await window.answer('newer', newer: _end);
    expect(window.asked, ['newer', 'newer']);
  });

  test('what did not come waits for the user', () async {
    final window = _Window(older: _more, newer: _end);
    final loaded = await _load(window);
    await window.answer('older', older: _failed);
    expect(window.asked, ['older']);

    loaded.loadOlder();
    expect(window.asked, ['older', 'older']);
    await window.answer('older', older: _failed);
    expect(window.asked, ['older', 'older']);
  });

  test('goes on at the top when nothing came that shows', () async {
    final window = _Window(first: chatter(3), older: _more, newer: _end);
    final loaded = await _load(window);
    expect(window.asked, isEmpty, reason: 'nobody knows what the user sees');

    loaded.look(_top);
    expect(window.asked, ['older']);
    await window.answer('older', older: _more);
    expect(window.asked, ['older', 'older']);
    await window.answer('older', older: _end);
    expect(window.asked, ['older', 'older']);
  });

  test('asks for more once everything that showed is gone', () async {
    final window = _Window(first: chatter(1), older: _more, newer: _end);
    await _load(window);
    expect(window.asked, isEmpty);

    window.change([const TimelineDiff.remove(index: 0)]);
    await pumpEventQueue();
    expect(window.asked, ['older']);
  });

  test('goes on at a gap when nothing came that shows', () async {
    final items = [
      ...chatter(1),
      const TimelineItem.gap(id: 'gap', state: GapState.open()),
      item(incoming('last', 'After the gap', sender: ada)),
    ];
    final window = _Window(first: items, older: _end, newer: _end);
    (await _load(window)).look(_top);
    expect(window.asked, ['gap']);

    await window.answer('gap');
    expect(window.asked, ['gap', 'gap']);
    window.change([const TimelineDiff.remove(index: 1)]);
    await window.answer('gap');
    expect(window.asked, ['gap', 'gap']);
  });

  test('asks for nothing once it is closed', () async {
    final window = _Window(older: _more, newer: _end);
    final loaded = LoadedWindow(window);
    await loaded.ready;
    loaded.dispose();
    await window.answer('older', older: _more);
    expect(window.asked, ['older']);
  });
}

/// What the page has of [window], once the first items are here.
Future<LoadedWindow> _load(_Window window) async {
  final loaded = LoadedWindow(window);
  addTearDown(loaded.dispose);
  await pumpEventQueue();
  return loaded;
}

/// A window that answers what it is asked when the test says so. As the real
/// one does, it first tells what is new, and then that the question is
/// answered.
class _Window with MockOpaque implements MessageWindow {
  _Window({
    this.first = const [],
    required WindowEdge older,
    required WindowEdge newer,
  }) : _now = MockValue(WindowEdges(older: older, newer: newer));

  final List<TimelineItem> first;
  final MockValue<WindowEdges> _now;
  final _changes = StreamController<List<TimelineDiff>>();
  final Map<String, Completer<void>> _open = {};

  /// What it was asked for, one after the other.
  final List<String> asked = [];

  Future<void> _ask(String what) {
    asked.add(what);
    return (_open[what] = Completer()).future;
  }

  void change(List<TimelineDiff> changes) => _changes.add(changes);

  Future<void> answer(
    String what, {
    WindowEdge? older,
    WindowEdge? newer,
  }) async {
    _now.value = WindowEdges(
      older: older ?? _now.value.older,
      newer: newer ?? _now.value.newer,
    );
    await pumpEventQueue();
    _open.remove(what)!.complete();
    await pumpEventQueue();
  }

  @override
  Stream<WindowEdges> edges() => _now.stream();

  @override
  Stream<List<TimelineDiff>> items() {
    change([TimelineDiff.reset(items: first)]);
    return _changes.stream;
  }

  @override
  WindowPlace place() => const WindowPlace();

  @override
  Future<void> loadOlder() => _ask('older');

  @override
  Future<void> loadNewer() => _ask('newer');

  @override
  Future<void> fillGap({required String gapId}) => _ask(gapId);
}
