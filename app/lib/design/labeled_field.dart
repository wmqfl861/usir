// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'tokens.dart';

/// A text field and what it is for: inside the field, or above it when it
/// does not fit there on one line. Fields cut off a label that is too long.
class LabeledField extends StatelessWidget {
  const LabeledField({
    super.key,
    required this.label,
    this.hasIcon = false,
    required this.field,
  });

  /// What to type into the field.
  final String label;

  /// Whether the field has an icon at its end.
  final bool hasIcon;

  /// Makes the field. The widget it gets belongs into
  /// [InputDecoration.label].
  final Widget Function(Widget label) field;

  @override
  Widget build(BuildContext context) => _NameAbove(
    name: label,
    hasIcon: hasIcon,
    field: (fits) => field(
      fits
          ? Text(label, maxLines: 1, overflow: TextOverflow.ellipsis)
          : Semantics(label: label, child: const SizedBox.shrink()),
    ),
  );
}

/// A field that shows what it is for only while it is empty, such as one to
/// search in ([InputDecoration.hintText]). Where that does not fit on one
/// line, it stands above the field, as with a [LabeledField]. Screen readers
/// say it also once something has been typed.
class HintedField extends StatelessWidget {
  const HintedField({
    super.key,
    required this.hint,
    required this.controller,
    this.hasIcon = false,
    this.multiline = false,
    required this.field,
  });

  /// What to type into the field.
  final String hint;

  /// What the user has typed.
  final TextEditingController controller;

  /// Whether the field has an icon while it is empty.
  final bool hasIcon;

  /// Whether the text in the field, and so the hint, can take several lines.
  final bool multiline;

  /// Makes the field. The text it gets belongs into
  /// [InputDecoration.hintText].
  final Widget Function(String hint) field;

  Widget _named(bool fits) => ListenableBuilder(
    listenable: controller,
    builder: (context, field) => Semantics(
      // As long as the field shows it, it also says it.
      label: fits && controller.text.isEmpty ? null : hint,
      child: field,
    ),
    child: field(fits ? hint : ''),
  );

  @override
  Widget build(BuildContext context) => multiline
      ? _named(true)
      : _NameAbove(name: hint, hasIcon: hasIcon, field: _named);
}

/// Puts the [name] of a field above it if it does not fit inside.
class _NameAbove extends StatelessWidget {
  const _NameAbove({
    required this.name,
    required this.hasIcon,
    required this.field,
  });

  final String name;
  final bool hasIcon;

  /// Makes the field, which shows its name if it [fits].
  final Widget Function(bool fits) field;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final styles = Theme.of(context).textTheme;
      final painter = TextPainter(
        text: TextSpan(text: name, style: styles.bodyLarge),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: 1,
      )..layout();
      final needed = painter.width;
      painter.dispose();
      const side = Gaps.l + Gaps.xs;
      const icon = minTapHeight + Gaps.xs;
      final available = constraints.maxWidth - side - (hasIcon ? icon : side);
      final fits = needed <= available;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.s,
        children: [
          if (!fits)
            // Screen readers say it with the field.
            ExcludeSemantics(
              child: Text(
                name,
                style: styles.bodyMedium!.copyWith(
                  color: UsirColors.of(context).muted,
                ),
              ),
            ),
          field(fits),
        ],
      );
    },
  );
}
