// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../communities/l10n/communities_localizations.dart';
import '../communities/member_parts.dart';
import 'admin_page.dart';
import 'l10n/community_admin_localizations.dart';
import 'setting_page.dart';

/// The members of a community whom its owner can hand it to. Once that is
/// done the page closes with true.
class TransferPage extends StatelessWidget {
  const TransferPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (_, community) => AdminPage.custom(
      community: community,
      title: CommunityAdminLocalizations.of(context).adminTransfer,
      body: community.actions.contains(CommunityAction.transfer)
          ? MembersValue(
              communityId: communityId,
              // The rows are gone once the community is somebody else's: what
              // comes after that goes by the context of the page.
              builder: (_, members) => _page(context, community, [
                for (final member in members)
                  if (member.actions.contains(MemberAction.transferTo)) member,
              ]),
            )
          : const NotAllowed(),
    ),
  );

  Future<void> _onChoose(BuildContext context, MemberEntry member) async {
    final done = await openPage<bool>(
      context,
      TransferToPage(communityId: communityId, member: member),
    );
    if ((done ?? false) && context.mounted) closePageOf(context, true);
  }

  Widget _page(
    BuildContext context,
    CommunityView community,
    List<MemberEntry> members,
  ) {
    final texts = CommunityAdminLocalizations.of(context);
    if (members.isEmpty) {
      return PagePlaceholder(
        icon: Icons.person_off_outlined,
        title: texts.adminTransferNone,
        text: texts.adminTransferNoneText(community.serverName),
      );
    }
    return MemberFinder(
      byAccount: true,
      builder: (_, field, fits) {
        final found = members.where(fits).toList();
        return ContentWidth(
          child: CustomScrollView(
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            slivers: [
              SliverPadding(
                padding: const EdgeInsets.fromLTRB(
                  Gaps.l,
                  Gaps.s,
                  Gaps.l,
                  Gaps.s,
                ),
                sliver: SliverToBoxAdapter(
                  child: NoticeCard(
                    text: texts.adminTransferWho(community.serverName),
                  ),
                ),
              ),
              SliverToBoxAdapter(child: field),
              if (found.isEmpty)
                SliverToBoxAdapter(
                  child: ListHeading(
                    text: CommunitiesLocalizations.of(context)
                        .communitiesNobodyFound,
                  ),
                ),
              SliverList.separated(
                itemCount: found.length,
                itemBuilder: (_, index) => MemberRow(
                  key: Key('transfer.${found[index].handle}'),
                  member: found[index],
                  onTap: () => _onChoose(context, found[index]),
                ),
                separatorBuilder: (_, _) => const ListRowDivider(),
              ),
              SliverPadding(
                padding: EdgeInsets.only(
                  bottom: Gaps.xl + MediaQuery.paddingOf(context).bottom,
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}

/// Hands a community over to [member]: who that is, what comes of it, and
/// the button. Nicknames can be the same, so the account stands there, too.
class TransferToPage extends StatelessWidget {
  const TransferToPage({
    super.key,
    required this.communityId,
    required this.member,
  });

  /// The community.
  final String communityId;

  /// Who is to be the owner; one whose account the user sees.
  final MemberEntry member;

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final userId = member.userId!;
    final name = memberName(context, member.displayName);
    return SettingPage(
      communityId: communityId,
      title: texts.adminTransfer,
      needs: CommunityAction.transfer,
      part: CommunityPart.settings,
      builder: (context, community, {required locked}) => [
        ProfileHeader(
          avatar: MemberAvatar(member: member, size: ProfileHeader.avatarSize),
          name: name,
          line: roleText(context, member.role),
        ),
        Section(
          children: [
            CopyRow(
              title: CommunitiesLocalizations.of(context).communitiesAccountId,
              value: userId,
            ),
          ],
        ),
        NoticeCard(
          tone: Tone.warning,
          title: texts.adminTransferSure(name),
          text: texts.adminTransferText,
        ),
      ],
      actions: (context, community) => [
        SettingAction(
          name: 'transfer',
          label: texts.adminTransferNow,
          danger: true,
          changes: [CommunityChange.transferTo(userId: userId)],
          done: texts.adminTransferred(name),
        ),
      ],
    );
  }
}
