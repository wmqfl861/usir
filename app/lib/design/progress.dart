// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'tokens.dart';

/// How far something long has come, such as an export or an upload. Screen
/// readers say what is going on when it begins, and the numbers when the user
/// goes there.
class ProgressLine extends StatelessWidget {
  const ProgressLine({super.key, required this.label, this.value, this.detail});

  /// What is going on now.
  final String label;

  /// From 0 to 1; null while nobody knows how much there is.
  final double? value;

  /// The numbers, such as "12 MB of 80 MB".
  final String? detail;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final texts = Theme.of(context).textTheme;
    return MergeSemantics(
      child: Semantics(
        liveRegion: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Gaps.s,
          children: [
            Text(label, style: texts.bodyLarge),
            LinearProgressIndicator(
              value: value,
              minHeight: 6,
              borderRadius: BorderRadius.circular(3),
              backgroundColor: colors.line,
            ),
            if (detail case final detail?)
              Semantics(
                // Part of the label, they would be said each time they
                // change.
                hint: detail,
                excludeSemantics: true,
                child: Text(
                  detail,
                  style: texts.bodyMedium!.copyWith(color: colors.muted),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
