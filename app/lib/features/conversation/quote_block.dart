// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';

/// The start of a message that another one answers, beside a stroke.
class QuoteBlock extends StatelessWidget {
  const QuoteBlock({super.key, required this.title, required this.text});

  /// Who wrote it.
  final String? title;

  /// What it says, on one line.
  final String text;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final styles = Theme.of(context).textTheme;
    return Container(
      padding: const EdgeInsetsDirectional.only(start: Gaps.s),
      decoration: BoxDecoration(
        border: BorderDirectional(
          start: BorderSide(color: colors.accent, width: 3),
        ),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (title case final title?)
            Text(
              title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: styles.labelMedium!.copyWith(color: colors.accent),
            ),
          Text(
            text,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: styles.bodyMedium!.copyWith(color: colors.muted),
          ),
        ],
      ),
    );
  }
}
