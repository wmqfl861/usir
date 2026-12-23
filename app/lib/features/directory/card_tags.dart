// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import 'categories.dart';
import 'directory_search_page.dart';
import 'l10n/directory_localizations.dart';

/// The tags of a community in the directory; each leads to the others that
/// have it.
class CardTags extends StatelessWidget {
  const CardTags({super.key, required this.tags});

  /// The tags.
  final List<String> tags;

  @override
  Widget build(BuildContext context) => Semantics(
    label: DirectoryLocalizations.of(context).directoryTags,
    explicitChildNodes: true,
    child: Wrap(
      spacing: Gaps.s,
      children: [
        for (final tag in tags)
          DirectoryChip(
            key: Key('preview.tag.$tag'),
            label: '#$tag',
            onTap: () => openPage<void>(context, DirectorySearchPage(tag: tag)),
          ),
      ],
    ),
  );
}
