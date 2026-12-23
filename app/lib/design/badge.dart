// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'tokens.dart';

/// How many things wait, such as unread messages: a number in a red pill, a
/// grey one for what does not call for attention. Shows nothing for 0.
class CountBadge extends StatelessWidget {
  const CountBadge({
    super.key,
    required this.count,
    this.quiet = false,
    this.semanticLabel,
  });

  /// How many; from 100 on it shows "99+".
  final int count;

  /// Whether it is grey, as for a muted chat.
  final bool quiet;

  /// What screen readers say instead of the bare number.
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) {
    if (count <= 0) return const SizedBox.shrink();
    final colors = UsirColors.of(context);
    return Container(
      constraints: const BoxConstraints(minWidth: 20, minHeight: 20),
      padding: const EdgeInsets.symmetric(horizontal: 6),
      decoration: BoxDecoration(
        color: quiet ? colors.muted : colors.badge,
        borderRadius: BorderRadius.circular(10),
      ),
      child: Center(
        widthFactor: 1,
        heightFactor: 1,
        child: Text(
          count > 99 ? '99+' : '$count',
          semanticsLabel: semanticLabel,
          style: Theme.of(context).textTheme.labelMedium!
              .copyWith(color: quiet ? colors.surface : colors.onBadge),
        ),
      ),
    );
  }
}

/// The [CountBadge] of something whose notifications can be off, with a sign
/// that says so. Shows nothing without both.
class UnreadBadge extends StatelessWidget {
  const UnreadBadge({
    super.key,
    required this.count,
    required this.semanticLabel,
    required this.muted,
    required this.mutedLabel,
  });

  /// How many messages have not been read.
  final int count;

  /// What screen readers say for them.
  final String semanticLabel;

  /// Whether the notifications are off.
  final bool muted;

  /// What screen readers say for the sign.
  final String mutedLabel;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    spacing: Gaps.xs,
    children: [
      if (muted)
        Icon(
          Icons.notifications_off_outlined,
          size: 16,
          color: UsirColors.of(context).muted,
          semanticLabel: mutedLabel,
        ),
      if (count > 0)
        CountBadge(count: count, quiet: muted, semanticLabel: semanticLabel),
    ],
  );
}

/// A few words that classify something, such as how a community is joined.
class Tag extends StatelessWidget {
  const Tag({super.key, required this.label, this.tone, this.icon});

  /// The words.
  final String label;

  /// Its colour; grey by default.
  final Tone? tone;

  /// A picture before the words.
  final IconData? icon;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final ink = tone?.ink(colors) ?? colors.muted;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: tone?.panel(colors) ?? colors.line,
        borderRadius: BorderRadius.circular(Corners.small),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: Gaps.s, vertical: 2),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: Gaps.xs,
          children: [
            if (icon != null) Icon(icon, size: 14, color: ink),
            Flexible(
              child: Text(
                label,
                style: Theme.of(context).textTheme.labelMedium!
                    .copyWith(color: ink),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
