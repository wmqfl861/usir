// SPDX-License-Identifier: AGPL-3.0-only

// The list of a conversation keeps what the user looks at in place while
// items come, go, move and change their height around it, and the place where
// they wait for what is to come; it follows new items only at its end; it
// never shows an empty screen beyond its ends; and it builds only what is
// near the screen, however long the list is.

import 'dart:async';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/features/conversation/anchored_list.dart';

const _height = 600.0;

/// A page with only the list, whose items are as high as [heights] says.
class _Page extends StatefulWidget {
  const _Page({
    super.key,
    required this.ids,
    required this.heights,
    this.start = const ListPlace.end(),
    this.ends = true,
  });

  final List<String> ids;
  final Map<String, double> heights;
  final ListPlace start;
  final bool ends;

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  final list = GlobalKey<AnchoredListState>();
  late List<String> ids = [...widget.ids];
  late Map<String, double> heights = {...widget.heights};
  late ListPlace start = widget.start;
  bool startWaits = false;
  bool follow = true;
  double keyboard = 0;
  SeenItems? seen;
  int built = 0;

  void change(VoidCallback change) => setState(() {
    ids = [...ids];
    change();
  });

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.topCenter,
    child: SizedBox(
      height: _height - keyboard,
      child: AnchoredList(
        key: list,
        ids: ids,
        start: start,
        startWaits: startWaits,
        follow: follow,
        onSeen: (items) => seen = items,
        above: widget.ends ? const SizedBox(height: 40, key: Key('top')) : null,
        below: widget.ends
            ? const SizedBox(height: 10, key: Key('bottom'))
            : null,
        itemBuilder: (context, index) {
          built++;
          return SizedBox(
            height: heights[ids[index]] ?? 50,
            child: Text(ids[index]),
          );
        },
      ),
    ),
  );
}

void main() {
  Future<_PageState> open(
    WidgetTester tester,
    List<String> ids, {
    Map<String, double> heights = const {},
    ListPlace start = const ListPlace.end(),
    bool ends = true,
  }) async {
    tester.view.physicalSize = const Size(400, _height);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final key = GlobalKey<_PageState>();
    await tester.pumpWidget(
      MaterialApp(
        home: Material(
          child: _Page(
            key: key,
            ids: ids,
            heights: heights,
            start: start,
            ends: ends,
          ),
        ),
      ),
    );
    await tester.pump();
    return key.currentState!;
  }

  List<String> items(int count, [String prefix = 'm']) => [
    for (var i = 0; i < count; i++) '$prefix$i',
  ];
  Finder box(String id) =>
      find.ancestor(of: find.text(id), matching: find.byType(SizedBox)).first;
  double top(WidgetTester tester, String id) => tester.getRect(box(id)).top;
  double bottom(WidgetTester tester, String id) =>
      tester.getRect(box(id)).bottom;

  /// The items that are at least partly on the screen, from the top.
  Map<String, Rect> onScreen(WidgetTester tester, [double height = _height]) {
    final shown = <String, Rect>{};
    for (final element in find.byType(Text).evaluate()) {
      final id = (element.widget as Text).data!;
      final rect = tester.getRect(box(id));
      if (rect.bottom > 0.01 && rect.top < height - 0.01) shown[id] = rect;
    }
    return Map.fromEntries(
      shown.entries.toList()
        ..sort((a, b) => a.value.top.compareTo(b.value.top)),
    );
  }

  Future<void> scroll(WidgetTester tester, double up) async {
    await tester.drag(find.byType(AnchoredList), Offset(0, up));
    await tester.pumpAndSettle();
  }

  testWidgets('opens at the end and scrolls to the first item', (tester) async {
    final page = await open(tester, items(100));
    expect(bottom(tester, 'm99'), _height - 10);
    expect(page.list.currentState!.atEnd, isTrue);
    expect(page.seen!.last, 99);
    expect(page.seen!.atEnd, isTrue);
    for (var i = 0; i < 20; i++) {
      await scroll(tester, 500);
    }
    expect(top(tester, 'm0'), 40);
    expect(page.seen!.first, 0);
    expect(page.seen!.atEnd, isFalse);
  });

  testWidgets('a short list stays at the bottom and does not scroll', (
    tester,
  ) async {
    final page = await open(tester, items(3));
    expect(bottom(tester, 'm2'), _height - 10);
    await scroll(tester, 300);
    expect(bottom(tester, 'm2'), _height - 10);
    page.change(() => page.ids.add('new'));
    await tester.pump();
    expect(bottom(tester, 'new'), _height - 10);
    page.change(() => page.ids.insertAll(0, items(40, 'old')));
    await tester.pump();
    expect(bottom(tester, 'new'), _height - 10);
  });

  testWidgets('opens at an item, as far as the ends allow', (tester) async {
    await open(tester, items(100), start: const ListPlace.item('m50'));
    expect(top(tester, 'm50'), _height * 0.2);
    await scroll(tester, 5000);
    expect(top(tester, 'm0'), 40);

    // Near the first item the list ends above it, not in the middle of an
    // empty screen.
    await tester.pumpWidget(const SizedBox());
    await open(tester, items(100), start: const ListPlace.item('m1'));
    expect(top(tester, 'm0'), 40);
    await tester.pumpWidget(const SizedBox());
    await open(tester, items(100), start: const ListPlace.item('m0'));
    expect(top(tester, 'm0'), 40);

    // And near the last one below it.
    await tester.pumpWidget(const SizedBox());
    await open(tester, items(100), start: const ListPlace.item('m98'));
    expect(bottom(tester, 'm99'), _height - 10);

    // With nothing to scroll the whole list is there.
    await tester.pumpWidget(const SizedBox());
    await open(tester, items(4), start: const ListPlace.item('m2'));
    expect(bottom(tester, 'm3'), _height - 10);
    await scroll(tester, 300);
    expect(bottom(tester, 'm3'), _height - 10);
  });

  testWidgets('follows new items at the end only', (tester) async {
    final page = await open(tester, items(50));
    page.change(() => page.ids.add('a'));
    await tester.pump();
    expect(bottom(tester, 'a'), _height - 10);

    await scroll(tester, 200);
    final before = top(tester, 'm45');
    page.change(() => page.ids.addAll(['b', 'c']));
    await tester.pump();
    expect(top(tester, 'm45'), before);
    expect(page.seen!.atEnd, isFalse);

    // Down again, item by item.
    await scroll(tester, -2000);
    expect(bottom(tester, 'c'), _height - 10);
    page.change(() => page.follow = false);
    await tester.pump();
    page.change(() => page.ids.add('d'));
    await tester.pump();
    expect(bottom(tester, 'c'), _height - 10);
  });

  testWidgets('goes to the end from anywhere', (tester) async {
    final page = await open(
      tester,
      items(300),
      start: const ListPlace.item('m10'),
    );
    final going = page.list.currentState!.toEnd();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    // Something comes in on the way.
    page.change(() => page.ids.add('late'));
    await tester.pumpAndSettle();
    await going;
    expect(bottom(tester, 'late'), _height - 10);
    // Up again to the first one, all the way.
    for (var i = 0; i < 40; i++) {
      await scroll(tester, 500);
    }
    expect(top(tester, 'm0'), 40);
  });

  testWidgets('shows an item that is asked for', (tester) async {
    final page = await open(tester, items(200));
    page.list.currentState!.show(const ListPlace.item('m20', fromTop: 0.5));
    await tester.pump();
    expect(top(tester, 'm20'), _height * 0.5);
    // The same place once more, after the user has gone on.
    await scroll(tester, 90);
    page.list.currentState!.show(const ListPlace.item('m20', fromTop: 0.5));
    await tester.pump();
    expect(top(tester, 'm20'), _height * 0.5);
    page.list.currentState!.show(const ListPlace.item('gone'));
    await tester.pump();
    expect(bottom(tester, 'm199'), _height - 10);
  });

  testWidgets('keeps the last items above the keyboard', (tester) async {
    final page = await open(tester, items(50));
    page.change(() => page.keyboard = 300);
    await tester.pump();
    expect(bottom(tester, 'm49'), 300 - 10);
    page.change(() => page.keyboard = 0);
    await tester.pump();
    expect(bottom(tester, 'm49'), _height - 10);
  });

  testWidgets('has no empty screen above after the keyboard closes', (
    tester,
  ) async {
    // The line is close to the first item when the keyboard closes.
    final page = await open(tester, items(16));
    page.change(() => page.keyboard = 400);
    await tester.pump();
    for (var i = 0; i < 6; i++) {
      await scroll(tester, 190);
    }
    expect(top(tester, 'm0'), 40);
    page.change(() => page.ids.insert(2, 'between'));
    await tester.pump();
    page.change(() => page.keyboard = 0);
    await tester.pump();
    final rows = onScreen(tester);
    expect(rows.keys.first, 'm0');
    expect(rows.values.first.top, 40);
    expect(rows.values.last.bottom, greaterThanOrEqualTo(_height));
    // With too little for the screen, the end is at the bottom again.
    page.change(() => page.keyboard = 400);
    await tester.pump();
    page.change(() => page.ids.removeRange(3, 14));
    await tester.pump();
    page.change(() => page.keyboard = 0);
    await tester.pump();
    expect(bottom(tester, page.ids.last), _height - 10);
  });

  testWidgets('leaves the end however slowly the user goes', (tester) async {
    final page = await open(tester, items(50));
    final finger = await tester.startGesture(const Offset(200, 300));
    await finger.moveBy(const Offset(0, 20));
    await tester.pump();
    final before = bottom(tester, 'm49');
    for (var i = 0; i < 20; i++) {
      await finger.moveBy(const Offset(0, 0.5));
      await tester.pump();
    }
    expect(bottom(tester, 'm49'), closeTo(before + 10, 0.01));
    page.change(() => page.ids.add('new'));
    await tester.pump();
    expect(bottom(tester, 'm49'), closeTo(before + 10, 0.01));
    await finger.up();
    await tester.pumpAndSettle();
  });

  testWidgets('what changes its height moves nothing below it', (tester) async {
    final page = await open(
      tester,
      items(100),
      start: const ListPlace.item('m50'),
    );
    // On the way up the line stays behind, so that the items just below the
    // screen lie between the two.
    await scroll(tester, 250);
    final before = onScreen(tester);
    final below = page.ids[page.ids.indexOf(before.keys.last) + 2];
    page.change(() => page.heights[below] = 180);
    await tester.pump();
    expect(onScreen(tester), before);
    page.change(() => page.heights[below] = 20);
    await tester.pump();
    expect(onScreen(tester), before);

    // An item on the screen makes room above it.
    final grown = before.keys.elementAt(before.length - 3);
    page.change(() => page.heights[grown] = 80);
    await tester.pump();
    for (final id in before.keys.skip(before.length - 2)) {
      expect(top(tester, id), before[id]!.top);
    }
    expect(bottom(tester, grown), before[grown]!.bottom);
    expect(top(tester, grown), before[grown]!.top - 30);
  });

  testWidgets('an item that moves far away does not take the user with it', (
    tester,
  ) async {
    final page = await open(
      tester,
      items(100),
      start: const ListPlace.item('m50'),
    );
    final before = onScreen(tester);
    page.change(() {
      final last = before.keys.last;
      page.ids
        ..remove(last)
        ..insert(3, last);
    });
    await tester.pump();
    final after = onScreen(tester);
    for (final id in before.keys.take(before.length - 1)) {
      expect(after[id], before[id]);
    }
  });

  testWidgets('keeps its place while another page covers it', (tester) async {
    final page = await open(
      tester,
      items(200),
      start: const ListPlace.item('m100'),
    );
    final before = onScreen(tester);
    final navigator = tester.state<NavigatorState>(find.byType(Navigator));
    unawaited(
      navigator.push(
        MaterialPageRoute<void>(builder: (_) => const Placeholder()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('m100'), findsNothing);
    for (var i = 0; i < 3; i++) {
      page.change(() {
        page.ids.insertAll(0, items(50, 'old$i-'));
        page.ids.insertAll(page.ids.indexOf('m100'), items(9, 'new$i-'));
        page.ids.remove('m${110 + i}');
      });
      await tester.pump();
    }
    page.change(() => page.ids.add('end'));
    await tester.pump();
    navigator.pop();
    await tester.pumpAndSettle();
    final after = onScreen(tester);
    for (var i = 100; i < 109; i++) {
      expect(after['m$i'], before['m$i']);
    }
    expect(after.keys, contains('new2-8'));
  });

  group('where items are still to come', () {
    /// Opens at the item `gap`, behind which there are [after] others.
    Future<_PageState> openAtGap(WidgetTester tester, {int after = 20}) async {
      final page = await open(
        tester,
        [...items(30, 'old'), 'gap', ...items(after)],
        heights: {'gap': 40},
        start: const ListPlace.item('gap'),
      );
      page.change(() => page.startWaits = true);
      await tester.pump();
      return page;
    }

    /// More come in at the gap, and with [all] that is filled.
    void come(_PageState page, List<String> ids, {bool all = false}) =>
        page.change(() {
          final gap = page.ids.indexOf('gap');
          page.ids.insertAll(gap + 1, ids);
          if (!all) return;
          page
            ..ids.removeAt(gap)
            ..start = ListPlace.item(ids.first)
            ..startWaits = false;
        });

    testWidgets('they go below it, whatever else is on the screen', (
      tester,
    ) async {
      final page = await openAtGap(tester);
      final place = top(tester, 'gap');
      expect(place, closeTo(_height * 0.2, 0.01));

      come(page, items(50, 'later'));
      await tester.pump();
      expect(top(tester, 'gap'), place);
      expect(top(tester, 'later0'), place + 40);
      expect(find.text('m0'), findsNothing);

      // The first of them is what the user waited for.
      come(page, items(50, 'first'), all: true);
      await tester.pump();
      expect(top(tester, 'first0'), place);
      expect(bottom(tester, 'old29'), place);
    });

    testWidgets('they can come before it, and take its place', (tester) async {
      final page = await open(
        tester,
        items(20),
        start: const ListPlace.item('m0'),
      );
      page.change(() => page.startWaits = true);
      await tester.pump();
      final place = top(tester, 'm0');

      // What the user had read already.
      page.change(() => page.ids.insertAll(0, items(30, 'old')));
      await tester.pump();
      expect(top(tester, 'm0'), place);

      page.change(() {
        page
          ..ids.insertAll(30, items(30, 'first'))
          ..start = const ListPlace.item('first0');
      });
      await tester.pump();
      expect(top(tester, 'first0'), place);
      expect(bottom(tester, 'old29'), place);
    });

    testWidgets('they do so at the end of the list, too', (tester) async {
      final page = await openAtGap(tester, after: 3);
      expect(page.list.currentState!.atEnd, isTrue);
      final place = top(tester, 'gap');

      come(page, items(50, 'first'), all: true);
      await tester.pump();
      expect(top(tester, 'first0'), place);
      expect(page.list.currentState!.atEnd, isFalse);
    });

    testWidgets('that place stays wherever the user has scrolled it to', (
      tester,
    ) async {
      final page = await openAtGap(tester);
      for (final by in [250.0, -300.0]) {
        await scroll(tester, by);
        final place = top(tester, 'gap');
        come(page, items(50, 'by$by-'));
        await tester.pump();
        expect(top(tester, 'gap'), closeTo(place, 0.01));
        // The items around it change the side of the line.
        page.change(() => page.ids.insertAll(0, items(5, 'top$by-')));
        await tester.pump();
        expect(top(tester, 'gap'), closeTo(place, 0.01));
      }
      final place = top(tester, 'gap');
      come(page, items(50, 'first'), all: true);
      await tester.pump();
      expect(top(tester, 'first0'), closeTo(place, 0.01));
    });

    testWidgets('that place stays when the user has gone to another nearby', (
      tester,
    ) async {
      final page = await openAtGap(tester);
      page.list.currentState!.show(const ListPlace.item('m2', fromTop: 0.6));
      await tester.pump();
      final place = top(tester, 'gap');
      expect(place, closeTo(_height * 0.6 - 140, 0.01));
      come(page, items(50, 'first'), all: true);
      await tester.pump();
      expect(top(tester, 'first0'), closeTo(place, 0.01));
    });

    testWidgets('that place stays when the user has come from afar', (
      tester,
    ) async {
      final page = await openAtGap(tester);
      page.list.currentState!.show(const ListPlace.item('old5'));
      await tester.pump();
      await scroll(tester, -1000);
      final place = top(tester, 'gap');
      come(page, items(50, 'first'), all: true);
      await tester.pump();
      expect(top(tester, 'first0'), closeTo(place, 0.01));
    });

    testWidgets('nothing waits for them any more when nothing is to come', (
      tester,
    ) async {
      final page = await openAtGap(tester, after: 3);
      page.change(() => page.startWaits = false);
      await tester.pump();
      page.change(() => page.ids.addAll(items(8, 'new')));
      await tester.pump();
      expect(bottom(tester, 'new7'), closeTo(_height - 10, 0.01));
    });

    testWidgets('they move nothing once the user is further on', (
      tester,
    ) async {
      final page = await openAtGap(tester);
      await scroll(tester, -300);
      expect(onScreen(tester).keys, isNot(contains('gap')));
      final before = onScreen(tester);
      come(page, items(50, 'later'));
      await tester.pump();
      expect(onScreen(tester), before);

      page.list.currentState!.show(const ListPlace.end());
      await tester.pumpAndSettle();
      page.change(() => page.ids.add('new'));
      await tester.pump();
      expect(bottom(tester, 'new'), closeTo(_height - 10, 0.01));
    });

    testWidgets('the user who goes to the end gets there', (tester) async {
      final page = await openAtGap(tester);
      unawaited(page.list.currentState!.toEnd());
      await tester.pump();
      expect(onScreen(tester).keys, contains('gap'));
      come(page, items(50, 'first'), all: true);
      await tester.pumpAndSettle();
      expect(bottom(tester, 'm19'), closeTo(_height - 10, 0.01));
    });

    testWidgets('they come behind another page, too', (tester) async {
      final page = await openAtGap(tester);
      final place = top(tester, 'gap');
      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      unawaited(
        navigator.push(
          MaterialPageRoute<void>(builder: (_) => const Placeholder()),
        ),
      );
      await tester.pumpAndSettle();
      come(page, items(50, 'later'));
      await tester.pump();
      come(page, items(50, 'first'), all: true);
      await tester.pump();
      page.change(() => page.ids.insertAll(0, items(50, 'oldest')));
      await tester.pump();
      navigator.pop();
      await tester.pumpAndSettle();
      expect(top(tester, 'first0'), place);
    });
  });

  testWidgets('lets the user pull it beyond its end where phones do', (
    tester,
  ) async {
    final page = await open(tester, items(50));
    final finger = await tester.startGesture(const Offset(200, 300));
    for (var i = 0; i < 5; i++) {
      await finger.moveBy(const Offset(0, -30));
      await tester.pump();
    }
    final pulled = bottom(tester, 'm49');
    expect(pulled, lessThan(_height - 40));
    page.change(() => page.ids.add('new'));
    await tester.pump();
    expect(bottom(tester, 'new'), closeTo(pulled, 0.01));
    await finger.up();
    await tester.pumpAndSettle();
    expect(bottom(tester, 'new'), closeTo(_height - 10, 0.1));
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('a fling goes on through items that come in', (tester) async {
    final page = await open(tester, items(60));
    await tester.fling(find.byType(AnchoredList), const Offset(0, 300), 3000);
    await tester.pump(const Duration(milliseconds: 50));
    final position = onScreen(tester);
    page.change(() => page.ids.insertAll(0, items(200, 'old')));
    await tester.pump();
    expect(onScreen(tester).keys.first, position.keys.first);
    await tester.pumpAndSettle();
    // It went further than the 60 items there were.
    expect(page.seen!.first, lessThan(240));
  });

  testWidgets('what is on the screen stays, whatever changes', (tester) async {
    final random = Random(41);
    double someHeight() => 30.0 + random.nextInt(140);
    final page = await open(
      tester,
      items(120),
      heights: {for (final id in items(120)) id: someHeight()},
      start: const ListPlace.item('m60'),
    );
    var next = 0;
    for (var step = 0; step < 600; step++) {
      if (random.nextInt(3) == 0) {
        await tester.drag(
          find.byType(AnchoredList),
          Offset(0, random.nextInt(1600) - 800),
        );
        await tester.pump();
        await tester.pump(const Duration(seconds: 3));
      }
      final wasAtEnd = page.list.currentState!.atEnd;
      final before = onScreen(tester);
      final ids = page.ids;
      page.change(() {
        for (var i = random.nextInt(4); i >= 0; i--) {
          final at = random.nextInt(page.ids.length + 1);
          switch (random.nextInt(5)) {
            // A batch comes in at one of the ends, and as many go at the
            // other.
            case 0:
              final batch = items(20 + random.nextInt(60), 's$step-$i-');
              for (final id in batch) {
                page.heights[id] = someHeight();
              }
              if (random.nextBool()) {
                page.ids.insertAll(0, batch);
                page.ids.length = min(page.ids.length, 200);
              } else {
                page.ids.addAll(batch);
                page.ids.removeRange(0, max(0, page.ids.length - 200));
              }
            case 1:
              final id = 'n${next++}';
              page.heights[id] = someHeight();
              page.ids.insert(at, id);
            case 2:
              if (at < page.ids.length && page.ids.length > 40) {
                page.ids.removeAt(at);
              }
            case 3:
              if (at < page.ids.length) {
                final id = page.ids.removeAt(at);
                page.ids.insert(random.nextInt(page.ids.length + 1), id);
              }
            // An item that is not on the screen changes its height.
            case 4:
              if (at < page.ids.length && !before.containsKey(page.ids[at])) {
                page.heights[page.ids[at]] = someHeight();
              }
          }
        }
      });
      await tester.pump();
      final after = onScreen(tester);
      expect(after, isNotEmpty);
      if (wasAtEnd) {
        expect(after.keys.last, page.ids.last, reason: 'step $step');
        expect(after.values.last.bottom, closeTo(_height - 10, 0.01));
        continue;
      }
      // Those that are together still, the most of them, have not moved,
      // unless an end of the list forbids it.
      final together = <int, int>{};
      for (final id in before.keys.where(page.ids.contains)) {
        final by = page.ids.indexOf(id) - ids.indexOf(id);
        together[by] = (together[by] ?? 0) + 1;
      }
      if (together.isEmpty) continue;
      final atTop = after.keys.first == page.ids.first;
      final atEnd = after.keys.last == page.ids.last;
      if (!atTop && !atEnd) {
        final still = before.keys.where(
          (id) =>
              (after[id]?.bottom ?? 0) - before[id]!.bottom < 0.01 &&
              (after[id]?.bottom ?? 0) - before[id]!.bottom > -0.01,
        );
        expect(
          still.length,
          greaterThanOrEqualTo(together.values.reduce(max)),
          reason: 'step $step: $before, then $after',
        );
      }
      // Nothing is empty between the ends of the list.
      if (atTop) expect(after.values.first.top, lessThanOrEqualTo(40.01));
      if (!atTop) expect(after.values.first.top, lessThanOrEqualTo(0.01));
      if (!atEnd) {
        expect(after.values.last.bottom, greaterThanOrEqualTo(_height - 0.01));
      }
    }
  });

  testWidgets('builds what is near the screen, however long the list is', (
    tester,
  ) async {
    final page = await open(tester, items(10000));
    expect(page.built, lessThan(60));
    expect(find.byType(Text, skipOffstage: false), findsAtLeast(12));
    for (var i = 0; i < 30; i++) {
      await tester.drag(find.byType(AnchoredList), const Offset(0, 580));
      await tester.pump();
      expect(
        find.byType(Text, skipOffstage: false).evaluate().length,
        lessThan(40),
      );
    }
  });
}
