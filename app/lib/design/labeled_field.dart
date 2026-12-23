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
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final styles = Theme.of(context).textTheme;
      final painter = TextPainter(
        text: TextSpan(text: label, style: styles.bodyLarge),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        maxLines: 1,
      )..layout();
      final needed = painter.width;
      painter.dispose();
      const sides = 2 * (Gaps.l + Gaps.xs);
      final available =
          constraints.maxWidth - sides - (hasIcon ? minTapHeight : 0);
      final fits = needed <= available;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.s,
        children: [
          if (!fits)
            // Screen readers say it with the field.
            ExcludeSemantics(
              child: Text(
                label,
                style: styles.bodyMedium!.copyWith(
                  color: UsirColors.of(context).muted,
                ),
              ),
            ),
          field(
            fits
                ? Text(label, maxLines: 1, overflow: TextOverflow.ellipsis)
                : Semantics(label: label, child: const SizedBox.shrink()),
          ),
        ],
      );
    },
  );
}
