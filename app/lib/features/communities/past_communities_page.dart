// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'communities_page.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';

/// The communities that the user is no longer in, whose content is still on
/// the phone, and those that it did not come to; what happened last comes
/// first.
class PastCommunitiesPage extends StatelessWidget {
  const PastCommunitiesPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return UsirPage.custom(
      title: texts.communitiesPast,
      body: CommunitiesValue(
        builder: (context, communities) {
          if (communities == null) return const PageLoading();
          final past = [
            for (final community in communities)
              if (community.group == CommunityGroup.past) community,
          ]..sort(_lastFirst);
          if (past.isEmpty) {
            return PagePlaceholder(
              icon: Icons.history,
              title: texts.communitiesNoPast,
            );
          }
          return ContentWidth(
            child: CustomScrollView(
              slivers: [CommunityRows(communities: past)],
            ),
          );
        },
      ),
    );
  }

  /// By time, with those of which nobody knows it at the end.
  static int _lastFirst(CommunityView a, CommunityView b) {
    final byTime = (b.sinceMs ?? 0).compareTo(a.sinceMs ?? 0);
    return byTime != 0 ? byTime : a.name.compareTo(b.name);
  }
}
