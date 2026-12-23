// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/list_changes.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_value.dart';
import '../communities/l10n/communities_localizations.dart';
import '../messages/l10n/messages_localizations.dart';
import 'admin_page.dart';
import 'invite_problem.dart';
import 'invite_run_view.dart';
import 'invite_runs.dart';
import 'kept_list.dart';
import 'l10n/community_admin_localizations.dart';
import 'person_card.dart';
import 'reason_page.dart';

/// Who applied to join a community, for its owner and admins to let in or to
/// turn down.
class ApplicationsPage extends StatelessWidget {
  const ApplicationsPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: communityId,
      membersOnly: true,
      builder: (context, community) {
        final texts = CommunityAdminLocalizations.of(context);
        return AdminPage.custom(
          community: community,
          title: texts.adminApplications,
          body: community.actions.contains(CommunityAction.reviewApplications)
              ? OpenedCommunity(
                  communityId: communityId,
                  builder: (context, opened) =>
                      CoreList<JoinApplication, ApplicationListDiff>(
                        stream: (_) => opened.applications(),
                        arguments: [opened],
                        apply: applyApplicationChange,
                        builder: (context, applications) => applications == null
                            ? const PageLoading()
                            : _Applications(
                                community: community,
                                applications: applications,
                                readOnly: readOnly,
                              ),
                      ),
                )
              : PagePlaceholder(
                  icon: Icons.how_to_reg_outlined,
                  title: texts.adminApplicationsOff,
                  text: texts.adminApplicationsOffText,
                ),
        );
      },
    ),
  );
}

class _Applications extends StatefulWidget {
  const _Applications({
    required this.community,
    required this.applications,
    required this.readOnly,
  });

  final CommunityView community;
  final List<JoinApplication> applications;
  final bool readOnly;

  @override
  State<_Applications> createState() => _ApplicationsState();
}

class _ApplicationsState extends State<_Applications> {
  late InviteRuns _runs;

  /// Those that the user turned down on this page, and whether they banned
  /// the applicant with that.
  final _rejected = <JoinApplication, bool>{};

  String get _communityId => widget.community.communityId;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _runs = InviteRuns.of(context);
  }

  @override
  void dispose() {
    _runs.forgetEnded(
      (order) =>
          order.kind == InviteKind.approval &&
          order.communityId == _communityId,
    );
    super.dispose();
  }

  InviteOrder _orderOf(JoinApplication application) => (
    kind: InviteKind.approval,
    communityId: _communityId,
    userId: application.userId,
    appliedAtMs: application.appliedAtMs,
  );

  Future<void> _onReject(JoinApplication application) async {
    final texts = CommunityAdminLocalizations.of(context);
    final banned = await openPage<bool>(
      context,
      ReasonPage(
        heading: texts.adminRejectHeading(
          nameLine(application.displayName) ??
              MessagesLocalizations.of(context).messagesNameless,
        ),
        intro: texts.adminRejectText,
        action: texts.adminReject,
        onSend: (core, reason) => withCommunity(
          core,
          _communityId,
          (community) => community.rejectApplication(
            userId: application.userId,
            reason: reason,
          ),
        ),
        further: FurtherAction.ban(
          context,
          communityId: _communityId,
          userId: application.userId,
          action: texts.adminRejectAndBan,
        ),
        describe: (context, error) =>
            InviteProblem.of(context, InviteKind.approval, error).text,
      ),
    );
    if (banned != null && mounted) {
      setState(() => _rejected[application] = banned);
    }
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final settings = widget.community.settings;
    final style = Theme.of(context).textTheme.bodyMedium!
        .copyWith(color: UsirColors.of(context).muted);
    return ListenableBuilder(
      listenable: _runs,
      builder: (context, _) => KeptList<JoinApplication>(
        items: widget.applications,
        idOf: (application) => application.userId,
        above: [
          Text(
            settings?.historyVisible ?? true
                ? texts.adminApproveGives
                : texts.adminApproveGivesLess,
            style: style,
          ),
          Text(texts.adminTakesTime, style: style),
          if (settings?.joinQuestion?.trim() case final question?
              when question.isNotEmpty)
            Section(
              title: CommunitiesLocalizations.of(context).communitiesQuestion,
              children: [
                Padding(
                  padding: const EdgeInsets.all(Gaps.l),
                  child: Text(question),
                ),
              ],
            ),
        ],
        builder: _application,
        empty: PagePlaceholder(
          icon: Icons.how_to_reg_outlined,
          title: texts.adminApplicationsNone,
          text: texts.adminApplicationsNoneText,
        ),
      ),
    );
  }

  Widget _application(
    BuildContext context,
    JoinApplication application, {
    required bool waits,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    final answer = application.answer?.trim() ?? '';
    final asked = widget.community.settings?.joinQuestion != null;
    return PersonCard(
      userId: application.userId,
      name: application.displayName,
      atMs: application.appliedAtMs,
      rows: [
        if (answer.isNotEmpty)
          PersonFact(title: texts.adminAnswer, child: Text(answer))
        else if (asked)
          PersonFact(
            title: texts.adminAnswer,
            child: Text(
              texts.adminNoAnswer,
              style: TextStyle(color: UsirColors.of(context).muted),
            ),
          ),
      ],
      children: _below(context, application, waits: waits),
    );
  }

  /// What the user can do about [application], or what came of it.
  List<Widget> _below(
    BuildContext context,
    JoinApplication application, {
    required bool waits,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    final order = _orderOf(application);
    final run = _runs[order];
    // Until the applicant is in, or on the way there, the application counts.
    if (run == null || !run.running && !run.entered) {
      if (_rejected[application] case final banned?) {
        return [
          NoticeCard(
            text: banned ? texts.adminRejectedAndBanned : texts.adminRejected,
          ),
        ];
      }
      if (!waits) return [NoticeCard(text: texts.adminApplicationGone)];
    }
    final reject = UsirButton(
      key: Key('reject.${application.userId}'),
      label: texts.adminReject,
      rank: ButtonRank.secondary,
      onPressed: widget.readOnly ? null : () => _onReject(application),
    );
    if (run == null) {
      return [
        Row(
          spacing: Gaps.m,
          children: [
            Expanded(child: reject),
            Expanded(
              child: UsirButton(
                key: Key('approve.${application.userId}'),
                label: texts.adminApprove,
                onPressed: widget.readOnly ? null : () => _runs.start(order),
              ),
            ),
          ],
        ),
      ];
    }
    return [
      InviteRunView(
        order: order,
        run: run,
        name: application.displayName,
        sent: texts.adminApproved,
      ),
      if (!run.running && !run.entered) reject,
    ];
  }
}
