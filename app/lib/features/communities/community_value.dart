// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/communities.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/list_changes.dart';
import '../../shell/core_values.dart';

/// Builds on the communities of the account, those it was in or applied to
/// included, and again whenever one changes.
class CommunitiesValue extends StatelessWidget {
  const CommunitiesValue({super.key, required this.builder});

  /// Builds on the list, or on null before it is there.
  final Widget Function(BuildContext context, List<CommunityView>? communities)
  builder;

  @override
  Widget build(BuildContext context) =>
      CoreList<CommunityView, CommunityListDiff>(
        stream: (core) => core.communities().communityList(),
        apply: applyCommunityChange,
        builder: builder,
      );
}

/// Builds on one community of the account, and again whenever it changes.
class CommunityValue extends StatelessWidget {
  const CommunityValue({
    super.key,
    required this.communityId,
    required this.builder,
  });

  /// The community.
  final String communityId;

  /// Builds on the community. It gets null while [loaded] is false, and also
  /// when the community is not in the list, such as after the user declined
  /// the invitation to it.
  final Widget Function(
    BuildContext context,
    CommunityView? community, {
    required bool loaded,
  })
  builder;

  @override
  Widget build(BuildContext context) => CommunitiesValue(
    builder: (context, communities) => builder(
      context,
      communities
          ?.where((community) => community.communityId == communityId)
          .firstOrNull,
      loaded: communities != null,
    ),
  );
}
