// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'outside_page.dart';
import 'profile_page.dart';

/// A community of the account: the community itself for a member, and for
/// anybody else where they are with it. It changes over when they get in or
/// out while it is open.
class CommunityPage extends StatefulWidget {
  const CommunityPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<CommunityPage> createState() => _CommunityPageState();
}

class _CommunityPageState extends State<CommunityPage> {
  final _join = UserAction();
  final _leave = UserAction();

  @override
  void dispose() {
    _join.dispose();
    _leave.dispose();
    super.dispose();
  }

  Future<void> _onAccept() async {
    final communities = CoreScope.of(context).communities();
    _leave.clear();
    await _join.run(
      () => communities.joinCommunity(communityId: widget.communityId),
    );
  }

  Future<void> _onDecline() async {
    final texts = CommunitiesLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.communitiesDeclineTitle,
      text: texts.communitiesDeclineText,
      confirmLabel: texts.communitiesDecline,
    );
    if (!sure || !await _out() || !mounted) return;
    // It is off the list now, unless the user was in it before.
    toast(context, texts.communitiesDeclined);
    closePage(context);
  }

  Future<void> _onWithdraw() async {
    final texts = CommunitiesLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.communitiesWithdrawTitle,
      text: texts.communitiesWithdrawText,
      confirmLabel: texts.communitiesWithdraw,
    );
    if (!sure || !await _out() || !mounted) return;
    toast(context, texts.communitiesWithdrawn);
  }

  /// Takes the user out of the invitation or the application.
  Future<bool> _out() async {
    if (!mounted) return false;
    final communities = CoreScope.of(context).communities();
    _join.clear();
    return _leave.run(
      () => communities.leaveCommunity(communityId: widget.communityId),
    );
  }

  @override
  Widget build(BuildContext context) => CommunityValue(
    communityId: widget.communityId,
    builder: (context, community, {required loaded}) {
      if (community == null) {
        final texts = CommunitiesLocalizations.of(context);
        return UsirPage.custom(
          title: texts.communitiesCommunity,
          body: loaded
              ? PagePlaceholder(
                  icon: Icons.groups_outlined,
                  title: texts.communitiesGone,
                )
              : const PageLoading(),
        );
      }
      if (community.state is CommunityState_Member) {
        return CommunityProfilePage(community: community);
      }
      return ReadOnlyValue(
        builder: (context, readOnly) => OutsidePage(
          community: community,
          readOnly: readOnly,
          join: _join,
          leave: _leave,
          onAccept: _onAccept,
          onDecline: _onDecline,
          onWithdraw: _onWithdraw,
        ),
      );
    },
  );
}
