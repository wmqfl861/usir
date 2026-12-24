// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import 'communities_page.dart';
import 'community_value.dart';

/// Builds on how much waits for the user on the Communities page: the unread
/// messages of the communities that are not muted, and the invitations.
class CommunitiesWaiting extends StatelessWidget {
  const CommunitiesWaiting({super.key, required this.builder});

  /// Builds on the number, which is 0 until it is known.
  final Widget Function(BuildContext context, int count) builder;

  @override
  Widget build(BuildContext context) => CommunitiesValue(
    builder: (context, communities) {
      var count = 0;
      for (final community in communities ?? const <CommunityView>[]) {
        count += switch (community.group) {
          CommunityGroup.invited => 1,
          CommunityGroup.joined when !(community.mute?.muted ?? false) =>
            community.unread,
          _ => 0,
        };
      }
      return builder(context, count);
    },
  );
}
