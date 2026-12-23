// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_picture.dart';
import '../common/common.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';

/// The picture of a member, in the same colour as beside their messages.
class MemberAvatar extends StatelessWidget {
  const MemberAvatar({super.key, required this.member, required this.size});

  /// The member.
  final MemberEntry member;

  /// Its width and height.
  final double size;

  @override
  Widget build(BuildContext context) => Avatar(
    id: member.handle,
    name: member.displayName,
    image: CorePicture.maybe(context, member.avatar, width: size),
    size: size,
  );
}

/// One member in the list: the nickname, what they are in the community, and
/// for the owner and the admins the account.
class MemberRow extends StatelessWidget {
  const MemberRow({super.key, required this.member, required this.onTap});

  /// The member.
  final MemberEntry member;

  /// Opens the page about them.
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final muted = mutedText(context, member);
    return ListRow(
      leading: MemberAvatar(member: member, size: ListRow.leadingSize),
      title: memberName(context, member.displayName),
      line: switch (member.userId) {
        null => null,
        final id => TextSpan(text: id),
      },
      below: [
        if (muted != null)
          Text(
            muted,
            style: Theme.of(context).textTheme.bodyMedium!
                .copyWith(color: Tone.warning.ink(UsirColors.of(context))),
          ),
      ],
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: Gaps.xs,
        children: [
          if (member.isMe) Tag(label: texts.communitiesMe),
          if (member.role != CommunityRole.member)
            Tag(label: roleText(context, member.role), tone: Tone.info),
        ],
      ),
      onTap: onTap,
    );
  }
}

/// Members under headings that count them. A group without any does not show.
class MemberGroups extends StatelessWidget {
  const MemberGroups({super.key, required this.groups, required this.onChosen});

  /// The groups, some with an explanation below the heading.
  final List<
    ({
      String Function(int count) heading,
      List<MemberEntry> members,
      String? note,
    })
  >
  groups;

  /// Takes the member whom the user taps.
  final ValueChanged<MemberEntry> onChosen;

  @override
  Widget build(BuildContext context) {
    if (groups.every((group) => group.members.isEmpty)) {
      return PagePlaceholder(
        icon: Icons.person_search_outlined,
        title: CommunitiesLocalizations.of(context).communitiesNobodyFound,
      );
    }
    return CustomScrollView(
      keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
      slivers: [
        for (final (:heading, :members, :note) in groups)
          if (members.isNotEmpty) ...[
            SliverToBoxAdapter(
              child: ListHeading(text: heading(members.length)),
            ),
            if (note != null) SliverToBoxAdapter(child: _Note(text: note)),
            SliverList.separated(
              itemCount: members.length,
              itemBuilder: (context, index) {
                final member = members[index];
                return MemberRow(
                  key: Key('member.${member.handle}'),
                  member: member,
                  onTap: () => onChosen(member),
                );
              },
              separatorBuilder: (context, index) => const ListRowDivider(),
            ),
          ],
        SliverPadding(
          padding: EdgeInsets.only(
            bottom: Gaps.xl + MediaQuery.paddingOf(context).bottom,
          ),
        ),
      ],
    );
  }
}

/// An explanation below a heading.
class _Note extends StatelessWidget {
  const _Note({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Gaps.l, 0, Gaps.l, Gaps.s),
    child: Text(
      text,
      style: Theme.of(context).textTheme.bodySmall!
          .copyWith(color: UsirColors.of(context).muted),
    ),
  );
}

/// Finds members among thousands by what the user writes into a field: the
/// nickname and, for those who see them, the account.
class MemberFinder extends StatefulWidget {
  const MemberFinder({
    super.key,
    required this.byAccount,
    required this.builder,
  });

  /// Whether the user sees the accounts.
  final bool byAccount;

  /// Builds on the field and on whether somebody is one of those that the
  /// user looks for.
  final Widget Function(
    BuildContext context,
    Widget field,
    bool Function(MemberEntry member) fits,
  )
  builder;

  @override
  State<MemberFinder> createState() => _MemberFinderState();
}

class _MemberFinderState extends State<MemberFinder> {
  final _find = TextEditingController();

  @override
  void dispose() {
    _find.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _find,
    builder: (context, _) {
      final words = _find.text.trim().toLowerCase();
      return widget.builder(
        context,
        _field(context),
        (member) =>
            words.isEmpty ||
            (member.displayName?.toLowerCase().contains(words) ?? false) ||
            (member.userId?.contains(words) ?? false),
      );
    },
  );

  Widget _field(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.s, Gaps.l, Gaps.s),
      child: TextField(
        key: const Key('members.find'),
        controller: _find,
        textInputAction: TextInputAction.search,
        decoration: InputDecoration(
          hintText: widget.byAccount
              ? texts.communitiesFindMemberOrId
              : texts.communitiesFindMember,
          prefixIcon: const Icon(Icons.search),
          suffixIcon: _find.text.isEmpty
              ? null
              : IconButton(
                  key: const Key('members.clear'),
                  tooltip: texts.communitiesFindClear,
                  icon: const Icon(Icons.close),
                  onPressed: _find.clear,
                ),
        ),
      ),
    );
  }
}

/// Until when a member cannot write, for the member and for those who can
/// lift it; it is nobody else's business.
String? mutedText(BuildContext context, MemberEntry member) {
  final until = member.mutedUntilMs;
  if (until == null || until <= clock.now().millisecondsSinceEpoch) return null;
  if (!member.isMe && !member.actions.contains(MemberAction.unmute)) {
    return null;
  }
  return CommunitiesLocalizations.of(context).communitiesMutedUntil(
    fullTime(context, DateTime.fromMillisecondsSinceEpoch(until)),
  );
}
