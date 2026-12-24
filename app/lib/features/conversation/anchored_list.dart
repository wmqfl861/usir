// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';

/// A list that grows and shrinks at both ends, and in the middle, while what
/// the user looks at stays where it is.
///
/// The items are named by [ids], the first at the top. Whatever comes, goes,
/// moves or changes its height, most of what is on the screen stays in
/// place, and of two halves that part the lower one. When the user is at the
/// end and [follow] is set, the list stays at the end instead, so that new
/// items come into view.
///
/// Only the items on the screen and a little beyond are built, however many
/// ids there are.
///
/// How it works: the list is two slivers that meet at a line. The one above
/// the line grows upwards from it, the one below downwards, so that what
/// comes and goes beyond the screen, seen from the line, moves nothing on
/// it. When the ids change between the line and the screen, the line moves
/// to the screen. And after every layout the list looks where the lowest
/// item is now, and moves itself by the difference.
class AnchoredList extends StatefulWidget {
  const AnchoredList({
    super.key,
    required this.ids,
    required this.itemBuilder,
    this.start = const ListPlace.end(),
    this.startWaits = false,
    this.follow = true,
    this.above,
    this.below,
    this.onSeen,
    this.keyboardDismissBehavior = ScrollViewKeyboardDismissBehavior.manual,
  });

  /// The items, from the top; no two are the same.
  final List<String> ids;

  /// Builds the item at an index of [ids].
  final IndexedWidgetBuilder itemBuilder;

  /// Where the list opens. It goes there again when nothing that was on the
  /// screen is left after a change.
  final ListPlace start;

  /// Whether items are still to come at [start], or below it. As long as it
  /// is on the screen, it is then what stays in place, also at the end of the
  /// list. If another item is [start] once they are here, that one takes its
  /// place.
  final bool startWaits;

  /// Whether new items at the end come into view while the user is there.
  final bool follow;

  /// Goes above the first item.
  final Widget? above;

  /// Goes below the last item.
  final Widget? below;

  /// Called after a frame that changed it with the part of [ids] that is on
  /// the screen, and once more after every change of the ids.
  final ValueChanged<SeenItems>? onSeen;

  /// Whether scrolling closes the keyboard.
  final ScrollViewKeyboardDismissBehavior keyboardDismissBehavior;

  @override
  State<AnchoredList> createState() => AnchoredListState();
}

/// A place in an [AnchoredList].
@immutable
class ListPlace {
  /// The end, with the last item at the bottom.
  const ListPlace.end() : id = null, fromTop = 0, _aboveEnd = 0;

  /// The upper edge of an item at [fromTop] of the height below the top, as
  /// far as the ends of the list allow; the end if there is no such item.
  const ListPlace.item(String this.id, {this.fromTop = 0.2}) : _aboveEnd = 0;

  const ListPlace._aboveEnd(this._aboveEnd) : id = null, fromTop = 0;

  /// The item; `null` for the end.
  final String? id;

  /// Where its upper edge goes, from 0 at the top to 1 at the bottom.
  final double fromTop;

  final double _aboveEnd;

  /// The scroll offset for this place in a list of [height] whose line is at
  /// the upper edge of the item, or at the end.
  double _offset(double height) =>
      id == null ? _aboveEnd : -height * (1 - fromTop);
}

/// The items of an [AnchoredList] that are on the screen, by index.
@immutable
class SeenItems {
  const SeenItems({
    required this.first,
    required this.last,
    required this.atEnd,
  });

  /// The uppermost one.
  final int first;

  /// The lowest one.
  final int last;

  /// Whether the list is at its end.
  final bool atEnd;

  @override
  bool operator ==(Object other) =>
      other is SeenItems &&
      other.first == first &&
      other.last == last &&
      other.atEnd == atEnd;

  @override
  int get hashCode => Object.hash(first, last, atEnd);

  @override
  String toString() => 'SeenItems($first..$last, atEnd: $atEnd)';
}

/// The state of an [AnchoredList], for scrolling it.
class AnchoredListState extends State<AnchoredList> {
  final _olderKey = GlobalKey();
  final _newerKey = GlobalKey();
  late final _Controller _controller = _Controller(this);

  /// The ids with [AnchoredList.above] and [AnchoredList.below] around them.
  late List<String> _rows;
  late Map<String, int> _indexes;

  /// How many of the rows are above the line.
  late int _line;

  /// Where the next layout puts the list; `null` when it stays where it is.
  ListPlace? _place;

  /// What the next layout keeps in place, from a change of the ids or the
  /// start of the layout to its end.
  _Screen? _before;

  /// The user asked for the end, and the list is on its way there.
  bool _goingToEnd = false;
  bool _reporting = false;
  SeenItems? _reported;

  static const _above = '\u0000above';
  static const _below = '\u0000below';

  _Position get _position => _controller.position as _Position;

  /// Whether the list is at its end.
  bool get atEnd =>
      _controller.hasClients &&
      _position.hasContentDimensions &&
      _position.pixels <= _position.minScrollExtent + 1;

  @override
  void initState() {
    super.initState();
    _setRows();
    _go(widget.start);
    _controller.addListener(_reportLater);
    _reportLater();
  }

  @override
  void didUpdateWidget(AnchoredList oldWidget) {
    super.didUpdateWidget(oldWidget);
    final rows = _rows;
    _setRows();
    if (!listEquals(rows, _rows)) {
      _hold(
        rows,
        following: oldWidget.follow,
        start: oldWidget.startWaits ? oldWidget.start.id : null,
      );
      _askForLayout();
      _reported = null;
    }
    _reportLater();
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  /// Goes to the end: the last stretch as a movement, the rest at once.
  Future<void> toEnd() async {
    if (MediaQuery.disableAnimationsOf(context) || !_controller.hasClients) {
      return show(const ListPlace.end());
    }
    show(
      ListPlace._aboveEnd(
        clampDouble(
          _position.pixels - _position.minScrollExtent,
          0,
          _position.viewportDimension,
        ),
      ),
    );
    _goingToEnd = true;
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted || !_goingToEnd || !_controller.hasClients) return;
    // The line is at the end now, so the end is at 0.
    await _position.animateTo(
      0,
      duration: const Duration(milliseconds: 250),
      curve: Curves.easeOutCubic,
    );
    _goingToEnd = false;
  }

  /// Goes to [place] at once.
  void show(ListPlace place) {
    _goingToEnd = false;
    if (_controller.hasClients) _position.goIdle();
    setState(() => _go(place));
    _askForLayout();
  }

  void _setRows() {
    _rows = [
      if (widget.above != null) _above,
      ...widget.ids,
      if (widget.below != null) _below,
    ];
    _indexes = {for (final (index, id) in _rows.indexed) id: index};
  }

  int? _indexOf(Key key) =>
      key is ValueKey<String> ? _indexes[key.value] : null;

  void _go(ListPlace place) {
    final row = _indexes[place.id];
    _place = row == null && place.id != null ? const ListPlace.end() : place;
    _line = row ?? _rows.length;
    _before = null;
  }

  /// A change of the ids far from the screen lays nothing out by itself, but
  /// the list has to know where its ends are now.
  void _askForLayout() =>
      _olderKey.currentContext?.findRenderObject()?.markNeedsLayout();

  /// Chooses the line for the rows that there are now in place of [rows],
  /// so that what is on the screen stays there: before all the item [start],
  /// if there is one at which others were still to come.
  void _hold(List<String> rows, {required bool following, String? start}) {
    if (_place case final place?) return _go(place);
    // Behind another page a change may come before the last one was laid out.
    // Only what was kept for that one says what is on the screen then.
    final laidOut = _before == null;
    final before = _before ??= _onScreen(rows, following: following);
    if (start != null && !_goingToEnd && _holdStart(before, start)) return;
    if (before.fromEnd case final distance?) {
      _line = _rows.length;
      _position.correctTo(distance);
      return;
    }
    // The items that moved by the same number of rows are together still. The
    // most of them stay; the lowest ones when it is as many.
    final counts = <int, int>{};
    for (final item in before.items) {
      if (_indexes[item.id] case final row?) {
        counts.update(row - item.row, (count) => count + 1, ifAbsent: () => 1);
      }
    }
    if (counts.isEmpty) return _go(widget.start);
    final shift = counts.entries
        .reduce((most, other) => other.value > most.value ? other : most)
        .key;
    final kept = [
      for (final item in before.items)
        if (_indexes[item.id] == item.row + shift) item,
    ];
    _before = _Screen(items: kept, inRange: before.inRange);
    if (laidOut && _sameToLine(rows, kept.first.row, shift)) {
      _line += shift;
      return;
    }
    // The line goes to where all of them stay on their side of it, so that
    // they are not built anew.
    final anchor = kept.first.older
        ? kept.first
        : kept.lastWhere((item) => !item.older);
    _line = anchor.row + shift + (anchor.older ? 1 : 0);
    _position.correctTo(-anchor.fromBottom);
  }

  /// Puts the upper edge of what is [AnchoredList.start] now where that of the
  /// item [start] was. Says no if that was not on the screen [before].
  bool _holdStart(_Screen before, String start) {
    final now = widget.start.id;
    final row = _indexes[now];
    if (now == null || row == null) return false;
    for (final item in before.items) {
      if (item.id != start || item.upper.isInfinite) continue;
      final held = _Placed(
        id: now,
        row: row,
        older: false,
        fromBottom: item.upper,
        upper: item.upper,
      );
      _before = _Screen(items: [held], inRange: before.inRange);
      _line = row;
      _position.correctTo(-item.upper);
      return true;
    }
    return false;
  }

  /// Whether the rows between the line and the one at [row] of [rows] are
  /// the same now, [shift] rows on.
  bool _sameToLine(List<String> rows, int row, int shift) {
    final from = math.min(row, _line);
    final to = math.max(row, _line);
    if (from + shift < 0 || to + shift > _rows.length) return false;
    for (var i = from; i < to; i++) {
      if (rows[i] != _rows[i + shift]) return false;
    }
    return true;
  }

  /// The rows that are laid out, with their edges as far as the next one
  /// tells them.
  Iterable<_Laid> _laidOut() sync* {
    for (final (key, older) in [(_newerKey, false), (_olderKey, true)]) {
      final sliver = key.currentContext?.findRenderObject();
      if (sliver is! RenderSliverMultiBoxAdaptor) continue;
      for (
        var child = sliver.firstChild;
        child != null;
        child = sliver.childAfter(child)
      ) {
        final near = sliver.childScrollOffset(child);
        if (near == null) continue;
        final next = sliver.childAfter(child);
        final far = next == null ? null : sliver.childScrollOffset(next);
        final slot = sliver.indexOf(child);
        yield older
            ? _Laid(
                row: _line - 1 - slot,
                older: true,
                lower: near,
                upper: far ?? double.infinity,
              )
            : _Laid(
                row: _line + slot,
                older: false,
                lower: far == null ? double.negativeInfinity : -far,
                upper: -near,
              );
      }
    }
  }

  /// What is on the screen since the last layout, which was one of [rows].
  _Screen _onScreen(List<String> rows, {required bool following}) {
    final bottom = _position.pixels;
    final top = bottom + _position.viewportDimension;
    return _Screen(
      items: [
        for (final laid in _laidOut())
          if (laid.upper > bottom && laid.lower < top)
            if (rows[laid.row] case final id && != _above && != _below)
              _Placed(
                id: id,
                row: laid.row,
                older: laid.older,
                fromBottom: laid.edge - bottom,
                upper: laid.upper - bottom,
              ),
      ]..sort((a, b) => b.row.compareTo(a.row)),
      fromEnd: _goingToEnd || (following && atEnd)
          ? bottom - _position.minScrollExtent
          : null,
      inRange: !_position.outOfRange,
    );
  }

  /// How far up what was on the screen [before] has moved, by the layout
  /// just now, which puts the end of the list at [end].
  double _movedSince(_Screen before, double end) {
    final bottom = _position.pixels;
    if (before.fromEnd case final distance?) return end + distance - bottom;
    final edges = {
      for (final laid in _laidOut()) (_rows[laid.row], laid.older): laid.edge,
    };
    for (final item in before.items) {
      if (edges[(item.id, item.older)] case final edge?) {
        return edge - bottom - item.fromBottom;
      }
    }
    return 0;
  }

  /// How high everything above the line is, as far as the last layout knows.
  double _olderExtent() {
    final sliver = _olderKey.currentContext?.findRenderObject();
    return sliver is RenderSliver ? sliver.geometry?.scrollExtent ?? 0 : 0;
  }

  void _reportLater() {
    if (_reporting || widget.onSeen == null) return;
    _reporting = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _reporting = false;
      // Nothing is laid out behind another page, and nobody sees it.
      if (!mounted || _before != null || _place != null) return;
      final items = _onScreen(_rows, following: false).items;
      if (items.isEmpty) return;
      final offset = widget.above == null ? 0 : 1;
      final seen = SeenItems(
        first: items.last.row - offset,
        last: items.first.row - offset,
        atEnd: atEnd,
      );
      if (seen == _reported) return;
      _reported = seen;
      widget.onSeen?.call(seen);
    });
  }

  @override
  Widget build(BuildContext context) {
    final offset = widget.above == null ? 0 : 1;
    Widget row(int index) => KeyedSubtree(
      key: ValueKey(_rows[index]),
      child: switch (_rows[index]) {
        _above => widget.above!,
        _below => widget.below!,
        _ => widget.itemBuilder(context, index - offset),
      },
    );
    return NotificationListener<ScrollMetricsNotification>(
      onNotification: (_) {
        _reportLater();
        return false;
      },
      child: CustomScrollView(
        controller: _controller,
        reverse: true,
        center: _olderKey,
        keyboardDismissBehavior: widget.keyboardDismissBehavior,
        slivers: [
          SliverList(
            key: _newerKey,
            delegate: SliverChildBuilderDelegate(
              (context, slot) => row(_line + slot),
              childCount: _rows.length - _line,
              addAutomaticKeepAlives: false,
              addSemanticIndexes: false,
              findChildIndexCallback: (key) {
                final index = _indexOf(key);
                return index == null || index < _line ? null : index - _line;
              },
            ),
          ),
          SliverList(
            key: _olderKey,
            delegate: SliverChildBuilderDelegate(
              (context, slot) => row(_line - 1 - slot),
              childCount: _line,
              addAutomaticKeepAlives: false,
              addSemanticIndexes: false,
              findChildIndexCallback: (key) {
                final index = _indexOf(key);
                return index == null || index >= _line
                    ? null
                    : _line - 1 - index;
              },
            ),
          ),
        ],
      ),
    );
  }
}

/// A row that is laid out.
class _Laid {
  const _Laid({
    required this.row,
    required this.older,
    required this.lower,
    required this.upper,
  });

  final int row;

  /// Above the line.
  final bool older;

  /// How far above the line its edges are, negative below it.
  final double lower;
  final double upper;

  /// The edge on the side of the line: only what lies between the two moves
  /// it.
  double get edge => older ? lower : upper;
}

/// What was on the screen.
class _Screen {
  const _Screen({required this.items, this.fromEnd, required this.inRange});

  /// The items, the lowest first.
  final List<_Placed> items;

  /// How far the list was from its end, if it stays there.
  final double? fromEnd;

  /// Whether the list was between its ends, and not pulled beyond one.
  final bool inRange;
}

/// An item that was on the screen.
class _Placed {
  const _Placed({
    required this.id,
    required this.row,
    required this.older,
    required this.fromBottom,
    required this.upper,
  });

  final String id;
  final int row;

  /// Above the line.
  final bool older;

  /// How far above the bottom of the screen its edge on the side of the line
  /// was.
  final double fromBottom;

  /// The same for its upper edge, as far as anyone knows.
  final double upper;
}

class _Controller extends ScrollController {
  _Controller(this.list) : super(keepScrollOffset: false);

  final AnchoredListState list;

  @override
  ScrollPosition createScrollPosition(
    ScrollPhysics physics,
    ScrollContext context,
    ScrollPosition? oldPosition,
  ) => _Position(
    list: list,
    physics: physics,
    context: context,
    oldPosition: oldPosition,
  );
}

/// The position of an [AnchoredList]: it goes where the list says at the
/// start of a layout, and at its end back to what was on the screen.
class _Position extends ScrollPositionWithSingleContext {
  _Position({
    required this.list,
    required super.physics,
    required super.context,
    super.oldPosition,
  }) : super(keepScrollOffset: false);

  final AnchoredListState list;

  /// The list has moved itself, and must not end up beyond its ends.
  bool _moved = false;

  void correctTo(double value) => correctBy(value - pixels);

  @override
  bool applyViewportDimension(double viewportDimension) {
    if (list._place case final place?) {
      if (viewportDimension > 0) {
        list._place = null;
        _moved = true;
        correctTo(place._offset(viewportDimension));
      }
    } else if (hasContentDimensions) {
      list._before ??= list._onScreen(
        list._rows,
        following: list.widget.follow,
      );
    }
    return super.applyViewportDimension(viewportDimension);
  }

  @override
  bool applyContentDimensions(double minScrollExtent, double maxScrollExtent) {
    // The framework ends the list at the line when what is above it does not
    // fill the screen. That would leave the screen empty above the first
    // item and hide what is below the line, so it ends at the first item.
    final max = maxScrollExtent > 0
        ? maxScrollExtent
        : math.max(
            minScrollExtent,
            math.min(0.0, list._olderExtent() - viewportDimension),
          );
    if (list._before case final before?) {
      list._before = null;
      final moved = list._movedSince(before, minScrollExtent);
      if (moved.abs() > Tolerance.defaultTolerance.distance) {
        _moved = before.inRange;
        correctBy(moved);
        return false;
      }
    }
    if (_moved) {
      final inRange = clampDouble(pixels, minScrollExtent, max);
      if (inRange != pixels) {
        correctPixels(inRange);
        return false;
      }
      _moved = false;
    }
    return super.applyContentDimensions(minScrollExtent, max);
  }
}
