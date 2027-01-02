// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'text_size.dart';
import 'tokens.dart';
import 'whole_text.dart';

/// One row of a long list, such as a chat: a picture, a name with a time, a
/// line below them and perhaps a badge. The rows fill the width and have a
/// thin line between them.
///
/// With large text only the name stays next to the picture. The rest goes
/// below them, and both get more lines before they are cut.
class ListRow extends StatelessWidget {
  const ListRow({
    super.key,
    required this.leading,
    required this.title,
    this.wholeTitle = false,
    this.time,
    this.line,
    this.wholeLine = false,
    this.below = const [],
    this.badge,
    this.trailing,
    this.onTap,
  });

  /// A picture, [leadingSize] wide.
  final Widget leading;

  /// The name, or in a few words what the row is about.
  final String title;

  /// Whether [title] goes on in another line where it does not fit, as the
  /// app's own words should. A name that somebody has given is cut there.
  final bool wholeTitle;

  /// When the latest thing happened, in as few letters as possible.
  final String? time;

  /// What the row says about it, on one line, or a few with large text.
  final InlineSpan? line;

  /// Whether [line] goes on in another line where it does not fit, see
  /// [wholeTitle]. The start is enough of a message, for example.
  final bool wholeLine;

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
    final isLarge = TextSizes.areLarge(context);
    final name = Expanded(
      child: wholeTitle
          ? WholeText(title, style: styles.titleMedium)
          : Text(
              title,
              maxLines: isLarge ? 2 : 1,
              overflow: TextOverflow.ellipsis,
              style: styles.titleMedium,
            ),
    );
    final when = switch (time) {
      null => null,
      final time => Text(
        time,
        style: styles.bodySmall!.copyWith(color: colors.muted),
      ),
    };
    final rest = [
      if (line != null || badge != null)
        Row(
          spacing: Gaps.s,
          children: [
            Expanded(
              child: line == null
                  ? const SizedBox.shrink()
                  : Text.rich(
                      line!,
                      maxLines: wholeLine
                          ? null
                          : isLarge
                          ? 3
                          : 1,
                      overflow: wholeLine ? null : TextOverflow.ellipsis,
                      style: styles.bodyMedium!.copyWith(color: colors.muted),
                    ),
            ),
            ?badge,
          ],
        ),
      ...below,
    ];
    final row = Padding(
      padding: const EdgeInsets.symmetric(horizontal: Gaps.l, vertical: 10),
      child: isLarge
          ? Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: Gaps.xs,
              children: [
                Row(spacing: Gaps.m, children: [leading, name]),
                ?when,
                ...rest,
                ?trailing,
              ],
            )
          : Row(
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
                        children: [name, ?when],
                      ),
                      ...rest,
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
