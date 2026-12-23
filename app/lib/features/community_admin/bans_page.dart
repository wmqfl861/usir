// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../communities/l10n/communities_localizations.dart';
import 'admin_page.dart';
import 'changes.dart';
import 'kept_list.dart';
import 'l10n/community_admin_localizations.dart';
import 'person_card.dart';

/// The accounts that are banned from a community, for its owner and admins,
/// who can lift a ban.
class BansPage extends StatelessWidget {
  const BansPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: communityId,
      membersOnly: true,
      builder: (context, community) => AdminPage.custom(
        community: community,
        title: CommunityAdminLocalizations.of(context).adminBans,
        body: community.actions.contains(CommunityAction.manageBans)
            ? OpenedCommunity(
                communityId: communityId,
                builder: (context, opened) => _lists(opened, readOnly),
              )
            : const NotAllowed(),
      ),
    ),
  );

  /// The bans, and the members for the names of those who are behind them.
  Widget _lists(Community opened, bool readOnly) =>
      CoreList<MemberEntry, MemberListDiff>(
        stream: (_) => opened.members(),
        arguments: [opened],
        apply: applyMemberChange,
        builder: (context, members) => CoreList<BannedAccount, BannedListDiff>(
          stream: (_) => opened.banned(),
          arguments: [opened],
          apply: applyBannedChange,
          builder: (context, banned) => banned == null
              ? const PageLoading()
              : _Bans(
                  opened: opened,
                  banned: banned,
                  team: {
                    for (final member in members ?? const <MemberEntry>[])
                      if (member.role != CommunityRole.member)
                        ?member.userId: memberName(context, member.displayName),
                  },
                  readOnly: readOnly,
                ),
        ),
      );
}

class _Bans extends StatefulWidget {
  const _Bans({
    required this.opened,
    required this.banned,
    required this.team,
    required this.readOnly,
  });

  final Community opened;
  final List<BannedAccount> banned;

  /// What the owner and the admins are called, by account.
  final Map<String, String> team;

  final bool readOnly;

  @override
  State<_Bans> createState() => _BansState();
}

class _BansState extends State<_Bans> {
  final _lift = UserAction();

  /// The account that [_lift] is about.
  String? _user;

  /// Those whose ban the user has lifted here.
  final _lifted = <String>{};

  @override
  void dispose() {
    _lift.dispose();
    super.dispose();
  }

  Future<void> _onLift(String user) async {
    if (_lift.running) return;
    setState(() => _user = user);
    final isLifted = await _lift.run(() => widget.opened.unban(userId: user));
    if (isLifted && mounted) setState(() => _lifted.add(user));
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return ListenableBuilder(
      listenable: _lift,
      builder: (context, _) => KeptList<BannedAccount>(
        items: widget.banned,
        idOf: (account) => account.userId,
        above: [
          Text(
            texts.adminBansText,
            style: Theme.of(context).textTheme.bodyMedium!
                .copyWith(color: UsirColors.of(context).muted),
          ),
        ],
        builder: _account,
        empty: PagePlaceholder(
          icon: Icons.block,
          title: texts.adminBansNone,
          text: null,
        ),
      ),
    );
  }

  Widget _account(
    BuildContext context,
    BannedAccount account, {
    required bool waits,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    final reason = account.reason?.trim() ?? '';
    return PersonCard(
      userId: account.userId,
      name: account.displayName,
      atMs: account.bannedAtMs,
      rows: [
        if (reason.isNotEmpty)
          PersonFact(title: texts.adminBanReason, child: Text(reason)),
        PersonFact(
          title: texts.adminBannedBy,
          child: Text(switch (account.bannedBy) {
            null => CommunitiesLocalizations.of(context).communitiesByOperator,
            final user => widget.team[user] ?? user,
          }),
        ),
      ],
      children: _below(context, account.userId, isBanned: waits),
    );
  }

  List<Widget> _below(
    BuildContext context,
    String user, {
    required bool isBanned,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    if (!isBanned) {
      return [
        NoticeCard(
          text: _lifted.contains(user)
              ? texts.adminUnbanned
              : texts.adminUnbannedElsewhere,
        ),
      ];
    }
    return [
      UsirButton(
        key: Key('unban.$user'),
        label: texts.adminUnban,
        rank: ButtonRank.secondary,
        busy: _lift.running && _user == user,
        onPressed: widget.readOnly ? null : () => _onLift(user),
      ),
      if (_lift.error case final error? when _user == user)
        ErrorNotice(error: error, text: _errorText(context, error)),
    ];
  }

  static String _errorText(BuildContext context, UsirError error) =>
      error.kind == ErrorKind.notFound
      ? CommunityAdminLocalizations.of(context).adminUnbannedElsewhere
      : changeErrorText(context, error);
}
