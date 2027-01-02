// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../messages/chat_actions.dart';
import 'channels_page.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'outside_page.dart';

/// A community of the account: its channels for a member, and for
/// anybody else where they are with it. It changes over when they get in or
/// out while it is open.
class CommunityPage extends StatefulWidget {
  const CommunityPage({super.key, required this.communityId, this.channel});

  /// The community.
  final String communityId;

  /// The key of the channel that a member sees first.
  final String? channel;

  @override
  State<CommunityPage> createState() => _CommunityPageState();
}

class _CommunityPageState extends State<CommunityPage> {
  final _join = UserAction();
  final _leave = UserAction();
  final _block = UserAction();
  final _delete = UserAction();
  late final _actions = [_join, _leave, _block, _delete];

  @override
  void dispose() {
    for (final action in _actions) {
      action.dispose();
    }
    super.dispose();
  }

  /// The user does something else now: what failed before is over.
  void _clear() {
    for (final action in _actions) {
      action.clear();
    }
  }

  Future<void> _onAccept() async {
    final communities = CoreScope.of(context).communities();
    _clear();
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
    closePageOf<void>(context);
  }

  /// Blocks first: who sent the invitation is known only for as long as it
  /// is there.
  Future<void> _onBlock(CommunityInviter inviter) async {
    _clear();
    final blocked = await blockAccount(
      context,
      _block,
      ChatTarget.member(
        communityId: widget.communityId,
        memberId: inviter.handle,
      ),
      name: inviterName(context, inviter),
      also: CommunitiesLocalizations.of(context).communitiesBlockInviterText,
    );
    if (blocked && await _out() && mounted) closePageOf<void>(context);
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

  /// Deletes what the phone has of [community], which the user is out of.
  Future<void> _onDelete(CommunityView community) async {
    final texts = CommunitiesLocalizations.of(context);
    final communities = CoreScope.of(context).communities();
    final sure = await confirm(
      context,
      title: texts.communitiesDeleteTitle(
        communityName(context, community.name),
      ),
      text: community.wasIn
          ? texts.communitiesDeleteText
          : texts.communitiesDeleteRowText,
      confirmLabel: texts.communitiesDeleteNow,
      danger: true,
    );
    if (!sure || !mounted) return;
    _clear();
    final deleted = await _delete.run(
      () => communities.forgetCommunity(communityId: widget.communityId),
    );
    if (!deleted || !mounted) return;
    toast(context, texts.communitiesDeleted);
    closePageOf<void>(context);
  }

  /// Takes the user out of the invitation or the application.
  Future<bool> _out() async {
    if (!mounted) return false;
    final communities = CoreScope.of(context).communities();
    _clear();
    return _leave.run(
      () => communities.leaveCommunity(communityId: widget.communityId),
    );
  }

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: widget.communityId,
    builder: (context, community) => community.state is CommunityState_Member
        ? Channels(community: community, channel: widget.channel)
        : ReadOnlyValue(
            builder: (context, readOnly) => LoggedInValue(
              builder: (context, loggedIn) => OutsidePage(
                community: community,
                readOnly: readOnly,
                loggedIn: loggedIn,
                join: _join,
                leave: _leave,
                block: _block,
                delete: _delete,
                onAccept: _onAccept,
                onDecline: _onDecline,
                onBlock: _onBlock,
                onWithdraw: _onWithdraw,
                onDelete: () => _onDelete(community),
              ),
            ),
          ),
  );
}
