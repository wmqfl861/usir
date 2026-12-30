// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/navigation.dart';
import '../../shell/website.dart';
import '../account/operator_contact.dart';
import '../common/common.dart';
import '../communities/community_parts.dart';
import '../communities/community_value.dart';
import '../reports/why_operator.dart';
import 'admin_page.dart';
import 'l10n/community_admin_localizations.dart';

/// Opens the [ClosingPage] of [community] from where the app says that it is
/// being closed; null for everybody but its owner, who alone gets to know
/// why.
VoidCallback? whyClosing(BuildContext context, CommunityView community) =>
    community.role == CommunityRole.owner
    ? () => openPage<void>(
        context,
        ClosingPage(communityId: community.communityId),
      )
    : null;

/// Why the operator of its server is closing a community, and what its owner
/// can do about it.
class ClosingPage extends StatelessWidget {
  const ClosingPage({super.key, required this.communityId});

  /// The community, which belongs to the user.
  final String communityId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) {
      final texts = CommunityAdminLocalizations.of(context);
      final dissolvesAtMs = community.dissolvesAtMs;
      if (community.role != CommunityRole.owner || dissolvesAtMs == null) {
        return AdminPage.custom(
          community: community,
          title: texts.adminClosingTitle,
          whileClosing: true,
          body: community.role == CommunityRole.owner
              // The operator thought better of it while this was open.
              ? PagePlaceholder(
                  key: const Key('closing.over'),
                  icon: Icons.check_circle_outline,
                  title: texts.adminClosingOver,
                  text: texts.adminClosingOverText,
                )
              : const NotAllowed(),
        );
      }
      return AdminPage(
        community: community,
        title: texts.adminClosingTitle,
        whileClosing: true,
        children: [
          ClosingNotice.inside(dissolvesAtMs: dissolvesAtMs),
          WhyOperator(
            // Closed once more, it may be for another reason.
            key: ValueKey(dissolvesAtMs),
            ask: _why,
            at: texts.adminClosingSince,
            below: (told) => _appeal(context, community, dissolvesAtMs, told),
          ),
        ],
      );
    },
  );

  Future<ToldByOperator?> _why(UsirApp core) => withCommunity(
    core,
    communityId,
    (community) async => switch (await community.closing()) {
      CommunityClosing(:final sinceMs, :final reason, :final message) => (
        atMs: sinceMs,
        reason: reason,
        message: message,
      ),
      null => null,
    },
  );

  static List<Widget> _appeal(
    BuildContext context,
    CommunityView community,
    int dissolvesAtMs,
    ToldByOperator? told,
  ) {
    final texts = CommunityAdminLocalizations.of(context);
    final isOfficial = community.serverName == UsirConstants.officialServerName;
    final until = fullTime(
      context,
      DateTime.fromMillisecondsSinceEpoch(dissolvesAtMs),
    );
    return [
      NoticeCard(
        key: const Key('closing.appeal'),
        title: texts.adminClosingAppeal,
        text: [
          isOfficial
              ? texts.adminClosingAppealOfficial(until)
              : texts.adminClosingAppealOwn(until),
          texts.adminClosingAppealKeep,
        ].join('\n\n'),
        actions: [
          if (isOfficial)
            UsirButton(
              key: const Key('closing.how'),
              label: texts.adminAppealHow,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: () => openWebsite(context, WebsitePage.appeals),
            ),
        ],
      ),
      if (!isOfficial)
        OwnOperatorContact(
          server: community.serverName,
          saysNeeds: told?.message == null,
        ),
    ];
  }
}
