// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../communities/file_space_bar.dart';
import '../communities/group_files_view.dart';
import 'admin_page.dart';
import 'l10n/community_admin_localizations.dart';

/// How much of the space for files each member of a community takes, the one
/// with the most first. A tap leads to the group files of one of them, where
/// the user can delete some. For the owner and the admins.
class FileUsagePage extends StatelessWidget {
  const FileUsagePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) {
      final texts = CommunityAdminLocalizations.of(context);
      return AdminPage.custom(
        community: community,
        title: texts.adminFileUsage,
        body: community.actions.contains(CommunityAction.manageFiles)
            ? _usage(community)
            : PagePlaceholder(
                icon: Icons.folder_off_outlined,
                title: texts.adminFileUsageOff,
                text: texts.adminFileUsageOffText,
              ),
      );
    },
  );

  Widget _usage(CommunityView community) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => OpenedCommunity(
      communityId: communityId,
      builder: (context, opened) => CoreValue(
        stream: (_) => opened.groupFilesState(),
        arguments: [opened],
        builder: (context, state) => _Usage(
          community: community,
          opened: opened,
          space: state?.space,
          me: session?.userId ?? '',
        ),
      ),
    ),
  );
}

class _Usage extends StatefulWidget {
  const _Usage({
    required this.community,
    required this.opened,
    required this.space,
    required this.me,
  });

  final CommunityView community;
  final Community opened;

  /// The space that they share, as far as its server has said.
  final FileSpace? space;

  /// The user's own account.
  final String me;

  @override
  State<_Usage> createState() => _UsageState();
}

class _UsageState extends State<_Usage> {
  List<MemberFileUsage>? _usage;
  UsirError? _error;

  /// Counts how often it was asked for: only the last answer counts.
  int _turn = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void didUpdateWidget(_Usage oldWidget) {
    super.didUpdateWidget(oldWidget);
    // Something was uploaded or deleted.
    if (widget.space?.usedBytes != oldWidget.space?.usedBytes) {
      unawaited(_load());
    }
  }

  Future<void> _load() async {
    final turn = ++_turn;
    List<MemberFileUsage>? usage;
    UsirError? failure;
    try {
      usage = await widget.opened.fileUsage();
    } on UsirError catch (error) {
      failure = error;
    }
    if (!mounted || turn != _turn) return;
    setState(() {
      _error = failure;
      // What was there is still about right.
      _usage = usage ?? _usage;
    });
  }

  void _again() {
    setState(() => _error = null);
    unawaited(_load());
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final usage = _usage;
    final error = _error;
    if (usage == null) {
      return error == null
          ? const PageLoading()
          : PageError(
              error: error,
              text: memberErrorText(context, error),
              onRetry: _again,
            );
    }
    return ContentWidth(
      child: CustomScrollView(
        slivers: [
          if (widget.space case final space?)
            SliverToBoxAdapter(child: FileSpaceBar(space: space)),
          if (error != null)
            SliverToBoxAdapter(
              child: Padding(
                padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.m, Gaps.l, 0),
                child: ErrorNotice(
                  error: error,
                  text: memberErrorText(context, error),
                  actions: [
                    UsirButton(
                      key: const Key('usage.retry'),
                      label: CommonLocalizations.of(context).commonRetry,
                      rank: ButtonRank.plain,
                      expand: false,
                      onPressed: _again,
                    ),
                  ],
                ),
              ),
            ),
          if (usage.isEmpty)
            SliverFillRemaining(
              child: PagePlaceholder(
                icon: Icons.folder_open_outlined,
                title: texts.adminFileUsageNone,
              ),
            )
          else ...[
            SliverToBoxAdapter(
              child: ListHeading(
                text: texts.adminFileUsageText(serverOfAccount(widget.me)),
              ),
            ),
            SliverList.separated(
              itemCount: usage.length,
              itemBuilder: (context, index) => _row(context, usage[index]),
              separatorBuilder: (context, index) => const ListRowDivider(),
            ),
          ],
          SliverPadding(
            padding: EdgeInsets.only(
              bottom: Gaps.xl + MediaQuery.paddingOf(context).bottom,
            ),
          ),
        ],
      ),
    );
  }

  Widget _row(BuildContext context, MemberFileUsage usage) => ListRow(
    key: Key('usage.${usage.handle}'),
    leading: Avatar(
      id: usage.handle,
      name: usage.displayName,
      size: ListRow.leadingSize,
    ),
    title: memberName(context, usage.displayName),
    line: TextSpan(text: usage.userId),
    trailing: Text(
      byteSize(context, usage.usedBytes.toInt()),
      style: Theme.of(context).textTheme.bodyLarge!
          .copyWith(color: UsirColors.of(context).muted),
    ),
    onTap: () => openPage<void>(
      context,
      MemberFilesPage(
        communityId: widget.community.communityId,
        handle: usage.handle,
        name: usage.displayName,
        mine: usage.userId == widget.me,
      ),
    ),
  );
}

/// The group files that one member of a community uploaded, for the owner and
/// the admins, who can delete them.
class MemberFilesPage extends StatelessWidget {
  const MemberFilesPage({
    super.key,
    required this.communityId,
    required this.handle,
    required this.name,
    required this.mine,
  });

  /// The community.
  final String communityId;

  /// The member, as in [MemberEntry.handle].
  final String handle;

  /// The nickname, if this phone knows it.
  final String? name;

  /// Whether that is the user.
  final bool mine;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    membersOnly: true,
    builder: (context, community) {
      final texts = CommunityAdminLocalizations.of(context);
      final none = PagePlaceholder(
        icon: Icons.folder_open_outlined,
        title: texts.adminFilesOfNone,
        text: texts.adminFilesOfNoneText,
      );
      final channel = community.channels
          .where((channel) => channel.kind == ChannelKind.files)
          .firstOrNull;
      return AdminPage.custom(
        community: community,
        title: texts.adminFilesOf(cutTo(16, memberName(context, name))),
        body: channel?.roomId == null
            ? none
            : GroupFilesView.only(
                community: community,
                channel: channel!,
                only: (file) =>
                    // What the operator deleted takes no space any more.
                    !file.deletedByOperator &&
                    file.content is! MessageContent_Recalled &&
                    (file.outgoing ? mine : file.sender?.memberId == handle),
                none: none,
              ),
      );
    },
  );
}
