// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'text_size.dart';
import 'tokens.dart';
import 'whole_text.dart';

/// A text on a coloured panel between the other content of a page: a hint, a
/// warning, or why something did not work. With large text the icon stands
/// above it.
class NoticeCard extends StatelessWidget {
  const NoticeCard({
    super.key,
    this.tone = Tone.info,
    this.title,
    required this.text,
    this.actions = const [],
    this.announce = false,
  });

  /// What it says, which decides its colour and icon.
  final Tone tone;

  /// The point of the text, in a few words.
  final String? title;

  /// The text.
  final String text;

  /// What the user can do about it: buttons that do not fill the width.
  final List<Widget> actions;

  /// Whether screen readers read it out when it appears, as they should for
  /// an error that a tap brought up.
  final bool announce;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final texts = Theme.of(context).textTheme;
    final isLarge = TextSizes.areLarge(context);
    final content = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (title case final title?) WholeText(title, style: texts.titleSmall),
        Text(text, style: texts.bodyMedium),
        if (actions.isNotEmpty) _Actions(children: actions),
      ],
    );
    return Semantics(
      container: true,
      liveRegion: announce,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: tone.panel(colors),
          borderRadius: BorderRadius.circular(Corners.medium),
        ),
        child: Padding(
          padding: const EdgeInsets.all(Gaps.m),
          child: Flex(
            direction: isLarge ? Axis.vertical : Axis.horizontal,
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: Gaps.s,
            children: [
              Icon(tone.icon, size: 20, color: tone.ink(colors)),
              if (isLarge) content else Expanded(child: content),
            ],
          ),
        ),
      ),
    );
  }
}

/// Buttons under a text, where the labels of plain ones start in line with
/// it.
class _Actions extends StatelessWidget {
  const _Actions({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => TextButtonTheme(
    data: TextButtonThemeData(
      style: Theme.of(context).textButtonTheme.style!.copyWith(
        padding: const WidgetStatePropertyAll(EdgeInsets.zero),
        minimumSize: const WidgetStatePropertyAll(
          Size(minTapHeight, minTapHeight),
        ),
        // Short labels, too, are narrower than the button.
        alignment: AlignmentDirectional.centerStart,
      ),
    ),
    child: Wrap(spacing: Gaps.l, runSpacing: Gaps.s, children: children),
  );
}

/// A line under the title bar about the state of the whole app, such as "no
/// network" or "read only". It is always there, so its text gets at most
/// twice as large, and only as large as fits in the height that the page has
/// for it: more would leave no room for the page.
class StatusBanner extends StatelessWidget {
  const StatusBanner({
    super.key,
    this.tone = Tone.warning,
    required this.text,
    this.onTap,
  });

  /// What it says, which decides its colour and icon.
  final Tone tone;

  /// The state.
  final String text;

  /// Opens more about it.
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final content = ConstrainedBox(
      constraints: BoxConstraints(minHeight: onTap == null ? 36 : minTapHeight),
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: Gaps.l,
          vertical: Gaps.s,
        ),
        child: Row(
          spacing: Gaps.s,
          children: [
            Icon(tone.icon, size: 18, color: tone.ink(colors)),
            Expanded(
              child: MediaQuery.withClampedTextScaling(
                maxScaleFactor: 2,
                child: WholeText(
                  text,
                  style: Theme.of(context).textTheme.bodyMedium,
                  fitsHeight: true,
                ),
              ),
            ),
            if (onTap != null) Icon(Icons.chevron_right, color: colors.muted),
          ],
        ),
      ),
    );
    return Material(
      color: tone.panel(colors),
      child: MergeSemantics(
        child: Semantics(
          liveRegion: true,
          button: onTap != null,
          child: onTap == null
              ? content
              : InkWell(onTap: onTap, child: content),
        ),
      ),
    );
  }
}

/// Several [StatusBanner]s, the most important one first. Where there is
/// little room it leaves some to the next, so that the user sees that there is
/// more, and they scroll.
class StatusBanners extends StatelessWidget {
  const StatusBanners({super.key, required this.children});

  /// The banners.
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => switch (children) {
    [] => const SizedBox.shrink(),
    [final only] => only,
    _ => LayoutBuilder(
      builder: (context, constraints) => SingleChildScrollView(
        primary: false,
        child: Column(
          children: [
            for (final child in children)
              ConstrainedBox(
                constraints: BoxConstraints(
                  maxHeight: constraints.maxHeight * 0.6,
                ),
                child: child,
              ),
          ],
        ),
      ),
    ),
  };
}
