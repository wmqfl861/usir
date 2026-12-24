// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'read_in_order.dart';
import 'text_size.dart';
import 'tokens.dart';
import 'whole_text.dart';

/// Rows that belong together, on one card: the building block of settings
/// and detail pages.
class Section extends StatelessWidget {
  const Section({super.key, this.title, this.footer, required this.children});

  /// What the rows are about, above the card.
  final String? title;

  /// An explanation below the card.
  final String? footer;

  /// The rows, with a thin line between them.
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final style = Theme.of(context).textTheme.bodyMedium!
        .copyWith(color: colors.muted);
    const inset = EdgeInsets.symmetric(horizontal: Gaps.l);
    return ReadInOrder(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (title case final title?)
            Padding(
              padding: inset.copyWith(bottom: Gaps.s),
              child: Semantics(header: true, child: Text(title, style: style)),
            ),
          Material(
            color: colors.surface,
            borderRadius: BorderRadius.circular(Corners.large),
            clipBehavior: Clip.antiAlias,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final (index, child) in children.indexed) ...[
                  if (index > 0) const Divider(indent: Gaps.l),
                  child,
                ],
              ],
            ),
          ),
          if (footer case final footer?)
            Padding(
              padding: inset.copyWith(top: Gaps.s),
              child: Text(footer, style: style),
            ),
        ],
      ),
    );
  }
}

/// One row of a [Section]: something with a name and perhaps a value, which
/// a tap opens.
class SectionRow extends StatelessWidget {
  const SectionRow({
    super.key,
    this.leading,
    required this.title,
    this.subtitle,
    this.isCode = false,
    this.value,
    this.trailing,
    this.onTap,
    this.opens,
    this.danger = false,
  });

  /// An icon or avatar before the title.
  final Widget? leading;

  /// The name.
  final String title;

  /// An explanation below the title.
  final String? subtitle;

  /// Whether [subtitle] is a code to compare with another one. Screen readers
  /// say its characters one by one.
  final bool isCode;

  /// The current value, after the title, or below it when there is no room.
  final String? value;

  /// Something after the title and the value, such as a badge.
  final Widget? trailing;

  /// What a tap does; without it the row only shows something.
  final VoidCallback? onTap;

  /// Whether the tap opens a page, which an arrow shows. By default every
  /// row with [onTap] does.
  final bool? opens;

  /// Whether the tap does something that cannot be undone.
  final bool danger;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final texts = Theme.of(context).textTheme;
    final row = _RowFrame(
      leading: leading,
      trailing: [
        ?trailing,
        if (opens ?? (onTap != null && !danger))
          Icon(Icons.chevron_right, color: colors.outline),
      ],
      // On one line while both fit; the value goes below otherwise.
      title: Wrap(
        alignment: WrapAlignment.spaceBetween,
        spacing: Gaps.m,
        children: [
          WholeText(
            title,
            style: texts.bodyLarge!.copyWith(
              color: danger ? colors.danger : null,
            ),
          ),
          if (value case final value?)
            WholeText(
              value,
              style: texts.bodyLarge!.copyWith(color: colors.muted),
            ),
        ],
      ),
      subtitle: subtitle,
      isCode: isCode,
    );
    if (onTap == null) return MergeSemantics(child: row);
    return MergeSemantics(
      child: Semantics(
        button: true,
        child: InkWell(onTap: onTap, child: row),
      ),
    );
  }
}

/// A row of a [Section] with a switch; a tap anywhere on it switches.
class SwitchRow extends StatelessWidget {
  const SwitchRow({
    super.key,
    this.leading,
    required this.title,
    this.subtitle,
    required this.value,
    required this.onChanged,
  });

  /// An icon before the title.
  final Widget? leading;

  /// What the switch turns on.
  final String title;

  /// What it does, and what it does not.
  final String? subtitle;

  /// Whether it is on.
  final bool value;

  /// Takes the new value; without it the switch cannot be changed now.
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) {
    final onChanged = this.onChanged;
    return MergeSemantics(
      child: InkWell(
        onTap: onChanged == null ? null : () => onChanged(!value),
        child: _RowFrame(
          leading: leading,
          trailing: [Switch(value: value, onChanged: onChanged)],
          title: _Title(title),
          subtitle: subtitle,
        ),
      ),
    );
  }
}

/// A row of a [Section] that is one of several choices.
class ChoiceRow extends StatelessWidget {
  const ChoiceRow({
    super.key,
    this.leading,
    required this.title,
    this.subtitle,
    required this.selected,
    required this.onTap,
  });

  /// An icon before the title.
  final Widget? leading;

  /// The choice.
  final String title;

  /// What it means.
  final String? subtitle;

  /// Whether it is the current one.
  final bool selected;

  /// Chooses it; without it the choice is not available now.
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    return MergeSemantics(
      child: Semantics(
        inMutuallyExclusiveGroup: true,
        checked: selected,
        enabled: onTap != null,
        child: InkWell(
          onTap: onTap,
          child: _RowFrame(
            leading: leading,
            trailing: [
              // The room stays when another row is chosen, so that the
              // texts do not move.
              Icon(
                Icons.check,
                color: selected ? colors.accent : Colors.transparent,
              ),
            ],
            title: _Title(title, color: onTap == null ? colors.muted : null),
            subtitle: subtitle,
          ),
        ),
      ),
    );
  }
}

/// A row of a [Section] that the user ticks, such as something they have to
/// have read; a tap anywhere on it does.
class CheckRow extends StatelessWidget {
  const CheckRow({
    super.key,
    required this.title,
    this.subtitle,
    required this.value,
    required this.onChanged,
  });

  /// What the tick stands for.
  final String title;

  /// An explanation below the title.
  final String? subtitle;

  /// Whether it is ticked.
  final bool value;

  /// Takes the new value; without it the row cannot be changed now.
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) {
    final onChanged = this.onChanged;
    return MergeSemantics(
      child: InkWell(
        onTap: onChanged == null ? null : () => onChanged(!value),
        child: _RowFrame(
          leading: Checkbox(
            value: value,
            onChanged: onChanged == null
                ? null
                : (ticked) => onChanged(ticked ?? false),
          ),
          trailing: const [],
          title: _Title(title),
          subtitle: subtitle,
        ),
      ),
    );
  }
}

/// The layout that every row shares. With large text only the title has
/// something next to it: what comes before it goes above, and the subtitle
/// has the whole width.
class _RowFrame extends StatelessWidget {
  const _RowFrame({
    required this.leading,
    required this.title,
    required this.subtitle,
    this.isCode = false,
    required this.trailing,
  });

  final Widget? leading;
  final Widget title;
  final String? subtitle;
  final bool isCode;
  final List<Widget> trailing;

  @override
  Widget build(BuildContext context) {
    final about = switch (subtitle) {
      null => null,
      final subtitle => Text.rich(
        TextSpan(text: subtitle, spellOut: isCode),
        style: Theme.of(context).textTheme.bodyMedium!
            .copyWith(color: UsirColors.of(context).muted),
      ),
    };
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 56),
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: Gaps.l,
          vertical: Gaps.m,
        ),
        child: TextSizes.areLarge(context)
            ? Column(
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (leading case final leading?)
                    Padding(
                      padding: const EdgeInsets.only(bottom: Gaps.s),
                      child: leading,
                    ),
                  Row(
                    spacing: Gaps.m,
                    children: [
                      Expanded(child: title),
                      ...trailing,
                    ],
                  ),
                  ?about,
                ],
              )
            : Row(
                spacing: Gaps.m,
                children: [
                  ?leading,
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [title, ?about],
                    ),
                  ),
                  ...trailing,
                ],
              ),
      ),
    );
  }
}

class _Title extends StatelessWidget {
  const _Title(this.title, {this.color});

  final String title;

  /// By default that of every text.
  final Color? color;

  @override
  Widget build(BuildContext context) => WholeText(
    title,
    style: Theme.of(context).textTheme.bodyLarge!.copyWith(color: color),
  );
}
