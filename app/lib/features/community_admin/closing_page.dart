// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../../shell/website.dart';
import '../common/common.dart';
import '../communities/community_parts.dart';
import '../communities/community_value.dart';
import '../reports/report_texts.dart';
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
          // Closed once more, it may be for another reason.
          _Told(key: ValueKey(dissolvesAtMs), communityId: communityId),
          _appeal(context, community, dissolvesAtMs),
        ],
      );
    },
  );

  static NoticeCard _appeal(
    BuildContext context,
    CommunityView community,
    int dissolvesAtMs,
  ) {
    final texts = CommunityAdminLocalizations.of(context);
    final isOfficial = community.serverName == UsirConstants.officialServerName;
    final until = fullTime(
      context,
      DateTime.fromMillisecondsSinceEpoch(dissolvesAtMs),
    );
    return NoticeCard(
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
            label: texts.adminClosingAppealHow,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: () => openWebsite(context, WebsitePage.appeals),
          ),
      ],
    );
  }
}

/// What the operator tells the owner. Nobody pushes it: this asks the
/// community's server when it appears.
class _Told extends StatefulWidget {
  const _Told({super.key, required this.communityId});

  final String communityId;

  @override
  State<_Told> createState() => _ToldState();
}

class _ToldState extends State<_Told> with AutomaticKeepAliveClientMixin {
  final _ask = UserAction();
  bool _hasAsked = false;
  bool _isAnswered = false;

  /// What the server says; null from one that is too old to tell.
  CommunityClosing? _closing;

  /// It does not ask again when the user has been at the end of the page.
  @override
  bool get wantKeepAlive => true;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_hasAsked) return;
    _hasAsked = true;
    unawaited(_load());
  }

  @override
  void dispose() {
    _ask.dispose();
    super.dispose();
  }

  Future<void> _load() => _ask.run(() async {
    final closing = await withCommunity(
      CoreScope.of(context),
      widget.communityId,
      (community) => community.closing(),
    );
    if (!mounted) return;
    setState(() {
      _isAnswered = true;
      _closing = closing;
    });
  });

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return ListenableBuilder(
      listenable: _ask,
      builder: (context, _) => switch (_ask.error) {
        final error? => ErrorNotice(
          error: error,
          actions: [
            UsirButton(
              key: const Key('closing.retry'),
              label: CommonLocalizations.of(context).commonRetry,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: _load,
            ),
          ],
        ),
        null when _isAnswered => _why(context),
        null => ProgressLine(
          label: CommunityAdminLocalizations.of(context).adminClosingAsking,
        ),
      },
    );
  }

  Widget _why(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final closing = _closing;
    final message = closing?.message;
    final why =
        closing?.reason?.label(context) ??
        (message == null ? texts.adminClosingNoReason : null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.xl,
      children: [
        Section(
          children: [
            if (closing != null)
              SectionRow(
                title: texts.adminClosingSince,
                subtitle: fullTime(
                  context,
                  DateTime.fromMillisecondsSinceEpoch(closing.sinceMs),
                ),
              ),
            if (why != null)
              SectionRow(title: texts.adminClosingReason, subtitle: why),
          ],
        ),
        // By itself, below a title that says whose words these are: the app
        // vouches for none of them.
        if (message != null)
          NoticeCard(
            key: const Key('closing.words'),
            title: texts.adminClosingWords,
            text: message,
          ),
      ],
    );
  }
}
