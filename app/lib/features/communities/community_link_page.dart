// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../common/common.dart';
import '../me/l10n/me_localizations.dart';
import 'community_parts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';

/// The QR code of a community, for others to scan, and its link to copy.
///
/// Every member can pass them on: they only lead to the community, and
/// whether somebody gets in with them depends on how people join. So the
/// page says that, and it changes as soon as the owner changes it.
class CommunityLinkPage extends StatelessWidget {
  const CommunityLinkPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) {
      final texts = CommunitiesLocalizations.of(context);
      final style = Theme.of(context).textTheme.bodyMedium!
          .copyWith(color: UsirColors.of(context).muted);
      final link = community.link;
      return UsirPage(
        title: texts.communitiesCode,
        children: [
          CommunityHeader(community: community),
          if (link != null) ...[
            Section(
              children: [
                Padding(
                  padding: const EdgeInsets.all(Gaps.xl),
                  child: Column(
                    spacing: Gaps.l,
                    children: [
                      QrCodeImage(
                        key: const Key('community.code'),
                        data: link,
                        semanticLabel: texts.communitiesCode,
                      ),
                      if (community.joinMode case final mode?) ...[
                        JoinModeLine(mode: mode),
                        Text(
                          _hint(texts, mode),
                          textAlign: TextAlign.center,
                          style: style,
                        ),
                      ],
                    ],
                  ),
                ),
              ],
            ),
            Column(
              spacing: Gaps.s,
              children: [
                UsirButton(
                  key: const Key('community.copyLink'),
                  label: MeLocalizations.of(context).meCodeCopy,
                  icon: Icons.link,
                  rank: ButtonRank.secondary,
                  onPressed: () => copyText(context, link),
                ),
                Text(
                  texts.communitiesCodeLink,
                  textAlign: TextAlign.center,
                  style: style,
                ),
              ],
            ),
          ],
        ],
      );
    },
  );

  static String _hint(CommunitiesLocalizations texts, JoinMode mode) =>
      switch (mode) {
        JoinMode.open => texts.communitiesCodeOpen,
        JoinMode.approval => texts.communitiesCodeApproval,
        JoinMode.invite => texts.communitiesCodeInvite,
      };
}
