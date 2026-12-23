// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'l10n/common_localizations.dart';

/// A page that asks for one thing, as each step of the sign-up does: a
/// heading, the content, and the buttons at the bottom of the screen, or
/// below the content when it is longer than the screen.
class StepPage extends StatelessWidget {
  const StepPage({
    super.key,
    this.step,
    required this.heading,
    this.intro,
    this.children = const [],
    this.actions = const [],
    this.barActions = const [],
    this.canLeave = true,
  });

  /// Which step of how many this page is, from 1.
  final (int, int)? step;

  /// What the page asks for.
  final String heading;

  /// Why, or how.
  final String? intro;

  /// The content.
  final List<Widget> children;

  /// The buttons, the most important first.
  final List<Widget> actions;

  /// Icon buttons at the end of the title bar.
  final List<Widget> barActions;

  /// Whether the title bar has an arrow that leads back. It has none where a
  /// `PopScope` keeps the user on the page for a while.
  final bool canLeave;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final texts = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(
        automaticallyImplyLeading: canLeave,
        actions: barActions,
        title: switch (step) {
          null => null,
          (final step, final count) => StepDots(
            step: step,
            count: count,
            semanticLabel: CommonLocalizations.of(context)
                .commonStep(step, count),
          ),
        },
      ),
      body: SafeArea(
        top: false,
        child: ContentWidth(
          child: CustomScrollView(
            // Moving the page puts the keyboard away.
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            slivers: [
              SliverPadding(
                padding: const EdgeInsets.fromLTRB(Gaps.xl, Gaps.l, Gaps.xl, 0),
                sliver: SliverList.list(
                  children: [
                    Semantics(
                      header: true,
                      child: WholeText(heading, style: texts.headlineSmall),
                    ),
                    if (intro case final intro?)
                      Padding(
                        padding: const EdgeInsets.only(top: Gaps.s),
                        child: Text(
                          intro,
                          style: texts.bodyLarge!.copyWith(color: colors.muted),
                        ),
                      ),
                    for (final child in children)
                      Padding(
                        padding: const EdgeInsets.only(top: Gaps.xl),
                        child: child,
                      ),
                  ],
                ),
              ),
              if (actions.isNotEmpty)
                SliverFillRemaining(
                  hasScrollBody: false,
                  child: Padding(
                    padding: const EdgeInsets.all(Gaps.xl),
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.end,
                      spacing: Gaps.s,
                      children: actions,
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
