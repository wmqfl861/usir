// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/communities.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/directory.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import '../directory/card_tags.dart';
import '../me/own_code_page.dart';
import '../messages/nameless_note.dart';
import '../reports/operator_report_page.dart';
import '../reports/operator_subject.dart';
import 'community_page.dart';
import 'community_parts.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';

/// What a community shows before joining, and the way in: joining it,
/// applying to it with an answer to its question, or how to get invited.
///
/// Every page that gets a [LinkTarget_Community] from `UsirApp.openLink`
/// opens this one, however the link came in.
class CommunityPreviewPage extends StatefulWidget {
  const CommunityPreviewPage({
    super.key,
    required this.communityId,
    required this.serverName,
    this.askFirst = false,
  }) : card = null;

  /// The page for a link or a QR code.
  CommunityPreviewPage.ofLink(LinkTarget_Community target, {super.key})
    : communityId = target.communityId,
      serverName = target.serverName,
      askFirst = target.askFirst,
      card = null;

  /// The page for a community that the directory found. There is nothing to
  /// ask first: everybody finds the same card there, so unlike with a link
  /// the community's server cannot tell who has opened it.
  CommunityPreviewPage.ofCard(DirectoryCard this.card, {super.key})
    : communityId = card.communityId,
      serverName = card.serverName,
      askFirst = false;

  /// The community.
  final String communityId;

  /// The server it is on.
  final String serverName;

  /// Whether the user has to agree before the app asks that server, as for
  /// links ([LinkTarget_Community.askFirst]).
  final bool askFirst;

  /// What the directory says of it, if the user found it there.
  final DirectoryCard? card;

  @override
  State<CommunityPreviewPage> createState() => _CommunityPreviewPageState();
}

class _CommunityPreviewPageState extends State<CommunityPreviewPage> {
  final _answer = TextEditingController();
  final _enter = UserAction();
  late bool _agreed = !widget.askFirst;

  /// Counts how often the page asked anew what the community is like.
  int _round = 0;

  @override
  void dispose() {
    _answer.dispose();
    _enter.dispose();
    super.dispose();
  }

  Future<void> _onEnter(CommunityPreview preview) async {
    final texts = CommunitiesLocalizations.of(context);
    final communities = CoreScope.of(context).communities();
    final id = widget.communityId;
    final answer = _answer.text.trim();
    final joins = preview.joinMode == JoinMode.open;
    final entered = await _enter.run(
      () => joins
          ? communities.joinCommunity(communityId: id)
          : communities.applyToCommunity(
              communityId: id,
              answer: preview.joinQuestion == null ? null : answer,
            ),
    );
    if (!mounted) return;
    if (!entered) {
      // The community may be another one by now than the page says.
      if (_enter.error?.kind == ErrorKind.forbidden) setState(() => _round++);
      return;
    }
    toast(
      context,
      joins ? texts.communitiesJoinedNow : texts.communitiesAppliedNow,
    );
    replacePageOf(context, CommunityPage(communityId: id), overFirst: true);
  }

  @override
  Widget build(BuildContext context) => CommunityValue(
    communityId: widget.communityId,
    builder: (context, community, {required loaded}) => ReadOnlyValue(
      builder: (context, readOnly) => ListenableBuilder(
        listenable: Listenable.merge([_enter, _answer]),
        builder: (context, _) =>
            _page(context, community, loaded: loaded, readOnly: readOnly),
      ),
    ),
  );

  Widget _page(
    BuildContext context,
    CommunityView? community, {
    required bool loaded,
    required bool readOnly,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    const banner = AccountBanner();
    if (!loaded) {
      return UsirPage.custom(
        title: texts.communitiesCommunity,
        banner: banner,
        body: const PageLoading(),
      );
    }
    // While the user is getting in, the page stays as it is.
    final known = community == null || _enter.running
        ? null
        : _known(context, community, readOnly: readOnly);
    return UsirPage(
      title: texts.communitiesCommunity,
      banner: banner,
      children:
          known ??
          [
            if (_agreed) ...[
              _Preview(
                key: ValueKey(_round),
                communityId: widget.communityId,
                serverName: widget.serverName,
                card: widget.card,
                community: community,
                readOnly: readOnly,
                builder: (context, preview) =>
                    _wayIn(context, community, preview, readOnly: readOnly),
              ),
            ] else
              ..._question(context),
          ],
    );
  }

  /// What to do with a community that the user is in, or cannot join; null
  /// for any other one. Its server is not asked.
  List<Widget>? _known(
    BuildContext context,
    CommunityView community, {
    required bool readOnly,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    final (text, button) = switch (community.state) {
      CommunityState_Member() => (
        texts.communitiesIsMember,
        texts.communitiesOpen,
      ),
      CommunityState_Invited() => (
        texts.communitiesIsInvited,
        texts.communitiesOpenInvitation,
      ),
      CommunityState_Applied() => (
        texts.communitiesIsApplied,
        texts.communitiesOpenApplication,
      ),
      CommunityState_Dissolved() => (texts.communitiesErrorDissolved, null),
      CommunityState_Left() ||
      CommunityState_Removed() ||
      CommunityState_Banned() ||
      CommunityState_Blocked() ||
      CommunityState_Rejected() ||
      CommunityState_JoinUndone() => (null, null),
    };
    if (text == null) return null;
    return [
      CommunityHeader(community: community),
      NoticeCard(key: const Key('preview.known'), text: text),
      if (button != null)
        UsirButton(
          key: const Key('preview.open'),
          label: button,
          onPressed: () => openOverFirstPage<void>(
            context,
            CommunityPage(communityId: community.communityId),
          ),
        )
      else
        ReportCommunityButton(
          subject: ReportedCommunity.of(community),
          readOnly: readOnly,
        ),
    ];
  }

  /// Asks the user whether to ask the server.
  List<Widget> _question(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return [
      Section(
        children: [
          SectionRow(title: texts.communitiesServer, value: widget.serverName),
          CopyRow(title: texts.communitiesId, value: widget.communityId),
        ],
      ),
      NoticeCard(
        title: texts.communitiesAsk,
        text: texts.communitiesAskText(widget.serverName),
      ),
      UsirButton(
        key: const Key('preview.goOn'),
        label: texts.communitiesGoOn,
        onPressed: () => setState(() => _agreed = true),
      ),
    ];
  }

  /// How to get into the community of [preview], which is [community] when
  /// the phone knows it.
  List<Widget> _wayIn(
    BuildContext context,
    CommunityView? community,
    CommunityPreview preview, {
    required bool readOnly,
  }) {
    if (preview.dissolvesAtMs case final dissolvesAtMs?) {
      return [
        ClosingNotice.outside(
          key: const Key('preview.closing'),
          dissolvesAtMs: dissolvesAtMs,
        ),
      ];
    }
    final texts = CommunitiesLocalizations.of(context);
    final question = preview.joinQuestion?.trim() ?? '';
    final max = preview.maxMembers;
    final full = max != null && preview.memberCount >= max;
    final enter = UsirButton(
      key: const Key('preview.enter'),
      label: preview.joinMode == JoinMode.open
          ? texts.communitiesJoin
          : texts.communitiesApply,
      busy: _enter.running,
      onPressed:
          readOnly ||
              // Somebody has to leave first; an application can wait.
              (full && preview.joinMode == JoinMode.open) ||
              (question.isNotEmpty && _answer.text.trim().isEmpty)
          ? null
          : () => _onEnter(preview),
    );
    return [
      if (community?.state case CommunityState_Blocked(
        block: CommunityBlock.serverThere,
      ))
        NoticeCard(
          key: const Key('preview.blocked'),
          text: texts.communitiesBlockedBefore(preview.serverName),
        ),
      if (community?.state is CommunityState_Banned)
        NoticeCard(
          key: const Key('preview.banned'),
          text: texts.communitiesBannedBefore,
        ),
      if (full && preview.joinMode != JoinMode.invite)
        NoticeCard(
          key: const Key('preview.full'),
          tone: Tone.warning,
          title: texts.communitiesFull,
          text: preview.joinMode == JoinMode.open
              ? texts.communitiesFullText(max)
              : texts.communitiesFullApplyText(max),
        ),
      if (question.isNotEmpty) ...[
        CommunityDescription(title: texts.communitiesQuestion, text: question),
        LabeledField(
          label: texts.communitiesAnswer,
          field: (label) => TextField(
            key: const Key('preview.answer'),
            controller: _answer,
            enabled: !readOnly,
            minLines: 2,
            maxLines: 6,
            maxLength: 500,
            textCapitalization: TextCapitalization.sentences,
            decoration: InputDecoration(
              label: label,
              helperText: texts.communitiesAnswerSeen,
            ),
          ),
        ),
      ],
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.m,
        children: [
          if (_enter.error case final error?)
            ErrorNotice(
              error: error,
              text: switch (community?.state) {
                CommunityState_Banned() when error.code == 'M_FORBIDDEN' =>
                  texts.communitiesErrorStillBanned,
                _ => communityErrorText(context, error),
              },
            ),
          if (preview.joinMode == JoinMode.invite)
            NoticeCard(
              key: const Key('preview.inviteOnly'),
              title: texts.communitiesInviteOnly,
              text: texts.communitiesInviteOnlyText,
              actions: [
                UsirButton(
                  key: const Key('preview.ownCode'),
                  label: texts.communitiesOwnCode,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: () => openPage<void>(context, const OwnCodePage()),
                ),
              ],
            )
          else ...[
            NamelessNote(
              text: texts.communitiesOwnNameless(memberName(context, null)),
              readOnly: readOnly,
              child: enter,
            ),
            Text(
              preview.joinMode == JoinMode.open
                  ? texts.communitiesJoinSeen
                  : texts.communitiesApplySeen,
              textAlign: TextAlign.center,
              style: Theme.of(context).textTheme.bodyMedium!
                  .copyWith(color: UsirColors.of(context).muted),
            ),
          ],
        ],
      ),
    ];
  }
}

/// Asks the server of a community what it is like, and shows that with
/// [builder] below it.
class _Preview extends StatefulWidget {
  const _Preview({
    super.key,
    required this.communityId,
    required this.serverName,
    required this.card,
    required this.community,
    required this.readOnly,
    required this.builder,
  });

  final String communityId;
  final String serverName;
  final DirectoryCard? card;

  /// What this phone knows of it from before.
  final CommunityView? community;
  final bool readOnly;
  final List<Widget> Function(BuildContext context, CommunityPreview preview)
  builder;

  @override
  State<_Preview> createState() => _PreviewState();
}

class _PreviewState extends State<_Preview> {
  final _look = UserAction();
  CommunityPreview? _preview;
  bool _asked = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_asked) return;
    _asked = true;
    _lookUp();
  }

  @override
  void dispose() {
    _look.dispose();
    super.dispose();
  }

  Future<void> _lookUp() async {
    final communities = CoreScope.of(context).communities();
    CommunityPreview? found;
    await _look.run(
      () async => found = await communities.previewCommunity(
        communityId: widget.communityId,
      ),
    );
    if (mounted && found != null) setState(() => _preview = found);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _look,
    builder: (context, _) {
      final texts = CommunitiesLocalizations.of(context);
      final preview = _preview;
      final _Preview(:card, :community) = widget;
      final name = preview?.name ?? card?.name;
      final description = card?.description?.trim() ?? '';
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.xl,
        children: [
          ProfileHeader(
            avatar: CommunityAvatar(
              communityId: widget.communityId,
              name: name,
              avatar: preview == null ? card?.avatar : preview.avatar,
              size: ProfileHeader.avatarSize,
            ),
            name: name == null ? null : communityName(context, name),
            line: widget.serverName,
          ),
          if (description.isNotEmpty)
            CommunityDescription(
              title: texts.communitiesDescription,
              text: description,
            ),
          if (card != null && card.tags.isNotEmpty) CardTags(tags: card.tags),
          if (preview != null) ...[
            JoinModeNotice(mode: preview.joinMode),
            Section(
              children: [
                SectionRow(
                  title: texts.communitiesMembers,
                  value: texts.communitiesMemberCount(preview.memberCount),
                ),
                SectionRow(
                  title: texts.communitiesJoinMode,
                  value: preview.joinMode.label(context),
                ),
              ],
            ),
            ...widget.builder(context, preview),
          ] else if (_look.error case final error?)
            ErrorNotice(
              error: error,
              text: communityErrorText(context, error),
              actions: [
                if (_mayPass(error))
                  UsirButton(
                    key: const Key('preview.retry'),
                    label: CommonLocalizations.of(context).commonRetry,
                    rank: ButtonRank.plain,
                    expand: false,
                    onPressed: _lookUp,
                  ),
              ],
            )
          else
            const SizedBox(height: 120, child: PageLoading()),
          if (community != null || name != null)
            ReportCommunityButton(
              subject: community != null
                  ? ReportedCommunity.of(community)
                  : ReportedCommunity(
                      communityId: widget.communityId,
                      name: name,
                    ),
              readOnly: widget.readOnly,
            ),
        ],
      );
    },
  );

  /// Whether asking once more may give another answer.
  static bool _mayPass(UsirError error) => switch (error.kind) {
    ErrorKind.notFound || ErrorKind.forbidden => false,
    _ => true,
  };
}
