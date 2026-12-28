// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'read_in_order.dart';
import 'system_bars.dart';
import 'tokens.dart';
import 'whole_text.dart';

/// A page below the tabs: a title bar and a list of sections, notices and
/// buttons, with the same distances on every page.
class UsirPage extends StatelessWidget {
  const UsirPage({
    super.key,
    required this.title,
    this.subtitle,
    this.actions = const [],
    this.banner,
    required List<Widget> this.children,
  }) : body = null;

  /// A page with a [body] of its own, such as a list that loads as it
  /// scrolls or a placeholder.
  const UsirPage.custom({
    super.key,
    required this.title,
    this.subtitle,
    this.actions = const [],
    this.banner,
    required Widget this.body,
  }) : children = null;

  /// The title in the bar. There it has only one line, so it gets smaller
  /// rather than losing its end.
  final String title;

  /// A line below the title, for what the user has to see all the time. It
  /// gets its size and colour from here, and shrinks rather than losing its
  /// end.
  final Widget? subtitle;

  /// Icon buttons at the end of the bar.
  final List<Widget> actions;

  /// A line under the bar about the state of the app.
  final Widget? banner;

  /// The content, one below the other.
  final List<Widget>? children;

  /// The content of [UsirPage.custom].
  final Widget? body;

  @override
  Widget build(BuildContext context) {
    final children = this.children;
    final content =
        body ??
        // The list keeps clear of the phone's buttons for all that is in it.
        _WithoutButtons(
          child: ContentWidth(
            child: ListView.separated(
              padding: EdgeInsets.fromLTRB(
                Gaps.l,
                Gaps.s,
                Gaps.l,
                Gaps.xl + MediaQuery.paddingOf(context).bottom,
              ),
              itemCount: children!.length,
              itemBuilder: (context, index) =>
                  ReadInOrder(child: children[index]),
              separatorBuilder: (context, index) =>
                  const SizedBox(height: Gaps.xl),
            ),
          ),
        );
    return SystemBars(
      child: Scaffold(
        appBar: AppBar(
          title: _Title(title: title, subtitle: subtitle),
          actions: actions,
        ),
        body: _BelowBanner(banner: banner, child: content),
      ),
    );
  }
}

/// Puts the [banner] of a page above the [child]. It gets at most two fifths
/// of the height, and makes way while the keyboard leaves hardly any.
class _BelowBanner extends StatelessWidget {
  const _BelowBanner({required this.banner, required this.child});

  final Widget? banner;
  final Widget child;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) => Column(
      children: [
        Offstage(
          offstage: constraints.maxHeight < 3 * minTapHeight,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: constraints.maxHeight * 0.4),
            child: banner,
          ),
        ),
        Expanded(child: child),
      ],
    ),
  );
}

/// Tells [child] that no buttons of the phone lie over it.
///
/// It goes around a list and not around everything in it. There Flutter 3.50
/// misses some changes of what the phone says about itself, such as the size of
/// the texts: those that come in the same frame as new colours of the app.
class _WithoutButtons extends StatelessWidget {
  const _WithoutButtons({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => MediaQuery.removePadding(
    context: context,
    removeBottom: true,
    child: child,
  );
}

/// The title in the bar of a page. Phones say the one that is there when the
/// page opens. One that takes its place, such as the name of a chat that has
/// loaded by now, is said because of this.
class _Title extends StatefulWidget {
  const _Title({required this.title, required this.subtitle});

  final String title;
  final Widget? subtitle;

  @override
  State<_Title> createState() => _TitleState();
}

class _TitleState extends State<_Title> {
  bool _isAnother = false;

  @override
  void didUpdateWidget(_Title oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.title != oldWidget.title) _isAnother = true;
  }

  @override
  Widget build(BuildContext context) => Semantics(
    liveRegion: _isAnother,
    child: switch (widget.subtitle) {
      null => WholeText(widget.title, onOneLine: true),
      final subtitle => Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          WholeText(widget.title, onOneLine: true),
          DefaultTextStyle(
            style: Theme.of(context).textTheme.bodySmall!
                .copyWith(color: UsirColors.of(context).muted),
            child: FittedBox(fit: BoxFit.scaleDown, child: subtitle),
          ),
        ],
      ),
    },
  );
}

/// Which step of how many: a row of dots, the past ones and the current one
/// filled.
class StepDots extends StatelessWidget {
  const StepDots({
    super.key,
    required this.step,
    required this.count,
    required this.semanticLabel,
  }) : assert(step >= 1 && step <= count);

  /// The current step, from 1.
  final int step;

  /// How many there are.
  final int count;

  /// What screen readers say.
  final String semanticLabel;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    return Semantics(
      label: semanticLabel,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: Gaps.s,
        children: [
          for (var i = 1; i <= count; i++)
            Container(
              width: i == step ? 20 : 8,
              height: 8,
              decoration: BoxDecoration(
                color: i <= step ? colors.accent : null,
                border: i <= step ? null : Border.all(color: colors.outline),
                borderRadius: BorderRadius.circular(4),
              ),
            ),
        ],
      ),
    );
  }
}

/// Keeps [child] readable on wide screens: at most [maxContentWidth] wide,
/// in the middle.
class ContentWidth extends StatelessWidget {
  const ContentWidth({super.key, required this.child});

  /// The content.
  final Widget child;

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.topCenter,
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: maxContentWidth),
      child: child,
    ),
  );
}
