// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';

/// A line between the messages: what happened, or a hint.
class TimelineLine extends StatelessWidget {
  const TimelineLine({
    super.key,
    required this.text,
    this.icon,
    this.busy = false,
    this.onTap,
  });

  /// What it says.
  final String text;

  /// A picture before the text.
  final IconData? icon;

  /// Whether something is on its way, in place of [icon].
  final bool busy;

  /// What a tap does.
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final ink = onTap == null ? colors.muted : colors.accent;
    final line = Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: Gaps.xl,
        vertical: Gaps.s,
      ),
      child: Text.rich(
        TextSpan(
          children: [
            if (busy || icon != null)
              WidgetSpan(
                alignment: PlaceholderAlignment.middle,
                child: Padding(
                  padding: const EdgeInsetsDirectional.only(end: Gaps.xs),
                  child: busy
                      ? const SizedBox.square(
                          dimension: 12,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : Icon(icon, size: 14, color: ink),
                ),
              ),
            TextSpan(text: text),
          ],
        ),
        textAlign: TextAlign.center,
        style: Theme.of(context).textTheme.bodySmall!.copyWith(color: ink),
      ),
    );
    if (onTap == null) return Center(child: line);
    return Material(
      type: MaterialType.transparency,
      child: InkWell(
        onTap: onTap,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: minTapHeight),
          child: Center(child: line),
        ),
      ),
    );
  }
}

/// A text between two strokes, which parts what is above it from what is
/// below: a day, or the new messages.
class TimelineDivider extends StatelessWidget {
  const TimelineDivider({super.key, required this.text, this.strong = false});

  /// What begins here.
  final String text;

  /// Whether it stands out, in colour and with the strokes.
  final bool strong;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final label = Text(
      text,
      textAlign: TextAlign.center,
      style: Theme.of(context).textTheme.labelMedium!
          .copyWith(color: strong ? colors.accent : colors.muted),
    );
    final stroke = Expanded(
      child: Divider(color: colors.accent, thickness: 1, height: 1),
    );
    // The strokes take the room that the label leaves.
    const widestLabel = BoxConstraints(maxWidth: 220);
    return Semantics(
      header: true,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.m, Gaps.l, Gaps.s),
        child: strong
            ? Row(
                spacing: Gaps.s,
                children: [
                  stroke,
                  ConstrainedBox(constraints: widestLabel, child: label),
                  stroke,
                ],
              )
            : Center(child: label),
      ),
    );
  }
}
