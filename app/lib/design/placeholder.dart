// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'tokens.dart';
import 'whole_text.dart';

/// What a page shows instead of its content: an icon, a text and perhaps
/// something to do. For lists without entries and for pages that could not
/// load.
class PagePlaceholder extends StatelessWidget {
  const PagePlaceholder({
    super.key,
    required this.icon,
    this.tone,
    required this.title,
    this.text,
    this.action,
  });

  /// A picture of what is missing.
  final IconData icon;

  /// The colour of the icon; a neutral one by default.
  final Tone? tone;

  /// What is so.
  final String title;

  /// Why, or what to do.
  final String? text;

  /// A button that does not fill the width.
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final texts = Theme.of(context).textTheme;
    return Center(
      // Scrolls when the text is larger than the page.
      child: SingleChildScrollView(
        padding: EdgeInsets.fromLTRB(
          Gaps.xxl,
          Gaps.xxl,
          Gaps.xxl,
          Gaps.xxl + MediaQuery.paddingOf(context).bottom,
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 48, color: tone?.ink(colors) ?? colors.outline),
            const SizedBox(height: Gaps.l),
            WholeText(
              title,
              style: texts.bodyLarge,
              textAlign: TextAlign.center,
            ),
            if (text case final text?) ...[
              const SizedBox(height: Gaps.s),
              Text(
                text,
                style: texts.bodyMedium!.copyWith(color: colors.muted),
                textAlign: TextAlign.center,
              ),
            ],
            if (action case final action?) ...[
              const SizedBox(height: Gaps.xl),
              action,
            ],
          ],
        ),
      ),
    );
  }
}
