// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'tokens.dart';

/// One row of a long list, such as a chat: a picture, a name with a time, a
/// line below them and perhaps a badge. The rows fill the width and have a
/// thin line between them.
class ListRow extends StatelessWidget {
  const ListRow({
    super.key,
    required this.leading,
    required this.title,
    this.time,
    this.line,
    this.below = const [],
    this.badge,
    this.trailing,
    this.onTap,
  });

  /// A picture, [leadingSize] wide.
  final Widget leading;

  /// The name.
  final String title;

  /// When the latest thing happened, in as few letters as possible.
  final String? time;

  /// What the row says about it, on one line.
  final InlineSpan? line;

  /// More lines below, which are never cut.
  final List<Widget> below;

  /// Something at the end of [line], such as the number of unread messages.
  final Widget? badge;

  /// Something at the end of the row, such as a button.
  final Widget? trailing;

  /// Opens it.
  final VoidCallback? onTap;

  /// The width of [leading].
  static const double leadingSize = 48;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final styles = Theme.of(context).textTheme;
    final muted = styles.bodyMedium!.copyWith(color: colors.muted);
    final row = Padding(
      padding: const EdgeInsets.symmetric(horizontal: Gaps.l, vertical: 10),
      child: Row(
        spacing: Gaps.m,
        children: [
          leading,
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 2,
              children: [
                Row(
                  crossAxisAlignment: CrossAxisAlignment.baseline,
                  textBaseline: TextBaseline.alphabetic,
                  spacing: Gaps.s,
                  children: [
                    Expanded(
                      child: Text(
                        title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: styles.titleMedium,
                      ),
                    ),
                    if (time case final time?)
                      Text(
                        time,
                        style: styles.bodySmall!.copyWith(color: colors.muted),
                      ),
                  ],
                ),
                if (line != null || badge != null)
                  Row(
                    spacing: Gaps.s,
                    children: [
                      Expanded(
                        child: line == null
                            ? const SizedBox.shrink()
                            : Text.rich(
                                line!,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: muted,
                              ),
                      ),
                      ?badge,
                    ],
                  ),
                ...below,
              ],
            ),
          ),
          ?trailing,
        ],
      ),
    );
    return Material(
      color: colors.surface,
      child: MergeSemantics(
        child: Semantics(
          button: onTap != null,
          child: InkWell(onTap: onTap, child: row),
        ),
      ),
    );
  }
}

/// What the [ListRow]s below it have in common.
class ListHeading extends StatelessWidget {
  const ListHeading({super.key, required this.text});

  /// The words.
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.l, Gaps.l, Gaps.s),
    child: Semantics(
      header: true,
      child: Text(
        text,
        style: Theme.of(context).textTheme.bodyMedium!
            .copyWith(color: UsirColors.of(context).muted),
      ),
    ),
  );
}

/// The thin line between two [ListRow]s, in line with their texts.
class ListRowDivider extends StatelessWidget {
  const ListRowDivider({super.key});

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: UsirColors.of(context).surface,
    child: const Divider(indent: Gaps.l + ListRow.leadingSize + Gaps.m),
  );
}

/// An icon on a round panel, as large as the picture of a person: the
/// [ListRow.leading] of a row that is about none.
class RowIcon extends StatelessWidget {
  const RowIcon({super.key, required this.icon, this.tone = Tone.info});

  /// The icon.
  final IconData icon;

  /// Its colours.
  final Tone tone;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    return Container(
      width: ListRow.leadingSize,
      height: ListRow.leadingSize,
      decoration: BoxDecoration(
        color: tone.panel(colors),
        shape: BoxShape.circle,
      ),
      child: Icon(icon, color: tone.ink(colors)),
    );
  }
}
