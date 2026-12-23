// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/communities.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../common/common.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';

/// Builds on the communities of the account, those it was in or applied to
/// included, and again whenever one changes.
class CommunitiesValue extends StatelessWidget {
  const CommunitiesValue({super.key, required this.builder});

  /// Builds on the list, or on null before it is there.
  final Widget Function(BuildContext context, List<CommunityView>? communities)
  builder;

  @override
  Widget build(BuildContext context) =>
      CoreList<CommunityView, CommunityListDiff>(
        stream: (core) => core.communities().communityList(),
        apply: applyCommunityChange,
        builder: builder,
      );
}

/// Builds on one community of the account, and again whenever it changes.
class CommunityValue extends StatelessWidget {
  const CommunityValue({
    super.key,
    required this.communityId,
    required this.builder,
  });

  /// The community.
  final String communityId;

  /// Builds on the community. It gets null while [loaded] is false, and also
  /// when the community is not in the list, such as after the user declined
  /// the invitation to it.
  final Widget Function(
    BuildContext context,
    CommunityView? community, {
    required bool loaded,
  })
  builder;

  @override
  Widget build(BuildContext context) => CommunitiesValue(
    builder: (context, communities) => builder(
      context,
      communities
          ?.where((community) => community.communityId == communityId)
          .firstOrNull,
      loaded: communities != null,
    ),
  );
}

/// A page about one community of the account. It waits until the community is
/// known, and says so when it is not in the list.
class PageOfCommunity extends StatelessWidget {
  const PageOfCommunity({
    super.key,
    required this.communityId,
    this.membersOnly = false,
    required this.builder,
  });

  /// The community.
  final String communityId;

  /// Whether the page is there only for its members: for anybody else it says
  /// where they are with the community.
  final bool membersOnly;

  /// Builds the page.
  final Widget Function(BuildContext context, CommunityView community) builder;

  @override
  Widget build(BuildContext context) => CommunityValue(
    communityId: communityId,
    builder: (context, community, {required loaded}) {
      if (community != null &&
          (!membersOnly || community.state is CommunityState_Member)) {
        return builder(context, community);
      }
      final texts = CommunitiesLocalizations.of(context);
      return UsirPage.custom(
        title: texts.communitiesCommunity,
        body: loaded
            ? PagePlaceholder(
                icon: Icons.groups_outlined,
                title: switch (community) {
                  null => texts.communitiesGone,
                  final community => stateText(context, community)!,
                },
              )
            : const PageLoading(),
      );
    },
  );
}

/// Opens the community [id] for [use] and lets go of it afterwards.
Future<T> withCommunity<T>(
  UsirApp core,
  String id,
  Future<T> Function(Community community) use,
) async {
  final community = await core.communities().openCommunity(communityId: id);
  try {
    return await use(community);
  } finally {
    community.dispose();
  }
}

/// Builds on the members of a community, as the user may see them, and again
/// whenever one changes. The community is open for as long as this is there.
class MembersValue extends StatefulWidget {
  const MembersValue({
    super.key,
    required this.communityId,
    this.frame,
    required this.builder,
  });

  /// The community.
  final String communityId;

  /// Puts a page around what shows until there are members, where [builder]
  /// builds a whole page.
  final Widget Function(Widget body)? frame;

  /// Builds on the members, in the order of the core library.
  final Widget Function(BuildContext context, List<MemberEntry> members)
  builder;

  @override
  State<MembersValue> createState() => _MembersValueState();
}

class _MembersValueState extends State<MembersValue> {
  UsirApp? _core;
  Community? _community;
  UsirError? _error;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (identical(core, _core)) return;
    _core = core;
    _open();
  }

  Future<void> _open() async {
    final core = _core!;
    _community?.dispose();
    _community = _error = null;
    try {
      final community = await core.communities().openCommunity(
        communityId: widget.communityId,
      );
      if (!mounted || !identical(core, _core)) return community.dispose();
      setState(() => _community = community);
    } on UsirError catch (error) {
      if (mounted && identical(core, _core)) setState(() => _error = error);
    }
  }

  @override
  void dispose() {
    _community?.dispose();
    super.dispose();
  }

  Widget _framed(Widget body) => widget.frame?.call(body) ?? body;

  @override
  Widget build(BuildContext context) => switch ((_community, _error)) {
    (final community?, _) => CoreList<MemberEntry, MemberListDiff>(
      stream: (_) => community.members(),
      arguments: [community],
      apply: applyMemberChange,
      builder: (context, members) => members == null
          ? _framed(const PageLoading())
          : widget.builder(context, members),
    ),
    (_, final error?) => _framed(
      PageError(
        error: error,
        text: communityErrorText(context, error),
        onRetry: () {
          _open();
          setState(() {});
        },
      ),
    ),
    _ => _framed(const PageLoading()),
  };
}
