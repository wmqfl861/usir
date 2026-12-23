// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';

/// A list of what waits for a decision of the user, in which nothing moves:
/// what goes away stays where it is until the page closes, and what is new
/// comes last. A button under the finger is never that of somebody else all
/// of a sudden, and the user sees what came of everything they decided.
class KeptList<T> extends StatefulWidget {
  const KeptList({
    super.key,
    required this.items,
    required this.idOf,
    required this.above,
    required this.builder,
    this.below = const [],
    required this.empty,
  });

  /// What waits now, in order.
  final List<T> items;

  /// What tells one from the other.
  final String Function(T item) idOf;

  /// What stands above the list.
  final List<Widget> above;

  /// Builds one of them. [waits] is false for one that went away.
  final Widget Function(BuildContext context, T item, {required bool waits})
  builder;

  /// What stands below the list.
  final List<Widget> below;

  /// What shows instead while there is none, and was none.
  final Widget empty;

  @override
  State<KeptList<T>> createState() => _KeptListState<T>();
}

class _KeptListState<T> extends State<KeptList<T>> {
  /// Every item since the page opened, as it was last.
  final _kept = <String, T>{};
  Set<String> _waiting = const {};

  @override
  void initState() {
    super.initState();
    _take();
  }

  @override
  void didUpdateWidget(KeptList<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    _take();
  }

  void _take() {
    _waiting = {for (final item in widget.items) widget.idOf(item)};
    for (final item in widget.items) {
      _kept[widget.idOf(item)] = item;
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_kept.isEmpty) return widget.empty;
    final kept = _kept.entries.toList();
    final above = widget.above;
    final below = widget.below;
    return ContentWidth(
      child: ListView.separated(
        padding: EdgeInsets.fromLTRB(
          Gaps.l,
          Gaps.s,
          Gaps.l,
          Gaps.xl + MediaQuery.paddingOf(context).bottom,
        ),
        itemCount: above.length + kept.length + below.length,
        itemBuilder: (context, index) {
          if (index < above.length) return above[index];
          final at = index - above.length;
          if (at >= kept.length) return below[at - kept.length];
          final MapEntry(:key, :value) = kept[at];
          return KeyedSubtree(
            key: Key('kept.$key'),
            child: widget.builder(
              context,
              value,
              waits: _waiting.contains(key),
            ),
          );
        },
        separatorBuilder: (context, index) => const SizedBox(height: Gaps.l),
      ),
    );
  }
}
