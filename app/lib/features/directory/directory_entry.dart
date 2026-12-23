// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import 'categories.dart';
import 'directory_search_page.dart';
import 'l10n/directory_localizations.dart';

/// The way to the public communities, at the top of the Communities tab:
/// what looks like a search field, and the interests.
class DirectoryEntry extends StatelessWidget {
  const DirectoryEntry({super.key});

  @override
  Widget build(BuildContext context) => CategoriesValue(
    builder: (context, categories) => Padding(
      padding: const EdgeInsets.symmetric(vertical: Gaps.s),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.s,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: Gaps.l),
            child: _Field(
              onTap: () => openPage<void>(
                context,
                DirectorySearchPage(categories: categories, typing: true),
              ),
            ),
          ),
          if (categories != null && categories.isNotEmpty)
            ChipLine(
              children: [
                for (final category in categories)
                  DirectoryChip(
                    key: Key('communities.category.${category.key}'),
                    label: categoryName(context, category),
                    onTap: () => openPage<void>(
                      context,
                      DirectorySearchPage(
                        categories: categories,
                        category: category.key,
                      ),
                    ),
                  ),
              ],
            ),
        ],
      ),
    ),
  );
}

/// Looks like a field, and opens the page that has it.
class _Field extends StatelessWidget {
  const _Field({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    return Material(
      color: colors.surface,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Corners.medium),
        side: BorderSide(color: colors.outline),
      ),
      clipBehavior: Clip.antiAlias,
      child: MergeSemantics(
        child: Semantics(
          button: true,
          child: InkWell(
            key: const Key('communities.search'),
            onTap: onTap,
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: minTapHeight),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: Gaps.m,
                  vertical: Gaps.s,
                ),
                child: Row(
                  spacing: Gaps.m,
                  children: [
                    Icon(Icons.search, color: colors.muted),
                    Expanded(
                      child: Text(
                        DirectoryLocalizations.of(context).directoryEntry,
                        style: Theme.of(context).textTheme.bodyLarge!
                            .copyWith(color: colors.muted),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
