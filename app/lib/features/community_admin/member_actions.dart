// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../communities/l10n/communities_localizations.dart';
import 'changes.dart';
import 'l10n/community_admin_localizations.dart';
import 'reason_page.dart';

/// What the owner and the admins of a community can do to [member], on the
/// page about them: what the core library offers, and nothing else.
class MemberActions extends StatefulWidget {
  const MemberActions({
    super.key,
    required this.community,
    required this.member,
    required this.readOnly,
    required this.onDone,
    required this.onOut,
  });

  /// The community.
  final CommunityView community;

  /// The member.
  final MemberEntry member;

  /// Whether nothing can be changed now.
  final bool readOnly;

  /// Called once the user has changed something about [member], with what to
  /// say about it. The list of members can know that before, and then this
  /// widget may be gone by now: what stands above it on the page has changed.
  final void Function(String said) onDone;

  /// Called in place of [onDone] once the user has taken [member] out of the
  /// community.
  final void Function(String said) onOut;

  @override
  State<MemberActions> createState() => _MemberActionsState();
}

class _MemberActionsState extends State<MemberActions> {
  final _change = UserAction();

  /// The row that [_change] is about.
  String? _row;

  String get _communityId => widget.community.communityId;

  /// Whoever may do something to a member sees the account.
  String get _userId => widget.member.userId!;

  String get _name => memberName(context, widget.member.displayName);

  bool get _isMuted =>
      (widget.member.mutedUntilMs ?? 0) > clock.now().millisecondsSinceEpoch;

  @override
  void didUpdateWidget(MemberActions oldWidget) {
    super.didUpdateWidget(oldWidget);
    final (before, now) = (oldWidget.member, widget.member);
    // What the server had still to confirm is there.
    if (before.role != now.role || before.mutedUntilMs != now.mutedUntilMs) {
      _change.clear();
    }
  }

  @override
  void dispose() {
    _change.dispose();
    super.dispose();
  }

  /// Carries out [change] for the row called [row].
  Future<void> _do(
    String row,
    CommunityChange change, {
    required String done,
  }) async {
    final core = CoreScope.of(context);
    final onDone = widget.onDone;
    _row = row;
    final changed = await _change.run(
      () => changeCommunity(core, _communityId, change),
    );
    if (changed) onDone(done);
  }

  Future<void> _onMute() async {
    final communities = CommunitiesLocalizations.of(context);
    final length = await choose<Duration>(
      context,
      title: CommunityAdminLocalizations.of(context).adminMuteHowLong(_name),
      choices: [
        for (final length in muteLengths)
          Choice(value: length, label: _lengthText(length)),
      ],
    );
    if (length == null || !mounted) return;
    final until = clock.now().add(length);
    await _do(
      'mute',
      CommunityChange.mute(
        userId: _userId,
        untilMs: until.millisecondsSinceEpoch,
      ),
      done: communities.communitiesMutedUntil(fullTime(context, until)),
    );
  }

  String _lengthText(Duration length) {
    final texts = CommonLocalizations.of(context);
    return length < const Duration(hours: 1)
        ? texts.commonWaitMinutes(length.inMinutes)
        : length < const Duration(days: 1)
        ? texts.commonWaitHours(length.inHours)
        : texts.commonWaitDays(length.inDays);
  }

  Future<void> _onUnmute() => _do(
    'unmute',
    CommunityChange.unmute(userId: _userId),
    done: CommunityAdminLocalizations.of(context).adminUnmuted,
  );

  Future<void> _onMakeAdmin() async {
    final texts = CommunityAdminLocalizations.of(context);
    final name = _name;
    final sure = await confirm(
      context,
      title: texts.adminMakeAdminSure(name),
      text: texts.adminMakeAdminText,
      confirmLabel: texts.adminMakeAdmin,
    );
    if (!sure || !mounted) return;
    await _do(
      'makeAdmin',
      CommunityChange.makeAdmin(userId: _userId),
      done: texts.adminMadeAdmin(name),
    );
  }

  Future<void> _onRevoke() async {
    final texts = CommunityAdminLocalizations.of(context);
    final name = _name;
    final sure = await confirm(
      context,
      title: texts.adminRevokeSure(name),
      text: texts.adminRevokeText,
      confirmLabel: texts.adminRevoke,
    );
    if (!sure || !mounted) return;
    await _do(
      'revokeAdmin',
      CommunityChange.revokeAdmin(userId: _userId),
      done: texts.adminRevoked(name),
    );
  }

  Future<void> _onRemove() async {
    final texts = CommunityAdminLocalizations.of(context);
    final (id, user, name, onOut) = (
      _communityId,
      _userId,
      _name,
      widget.onOut,
    );
    final banned = await openPage<bool>(
      context,
      ReasonPage(
        heading: texts.adminRemoveHeading(name),
        intro: texts.adminRemoveText,
        action: texts.adminRemoveNow,
        onSend: (core, reason) => withCommunity(
          core,
          id,
          (community) => community.removeMember(userId: user, reason: reason),
        ),
        further: widget.member.actions.contains(MemberAction.ban)
            ? FurtherAction.ban(
                context,
                communityId: id,
                userId: user,
                action: texts.adminRemoveAndBan,
              )
            : null,
        describe: _outErrorText,
      ),
    );
    if (banned == null) return;
    onOut(banned ? texts.adminBanned(name) : texts.adminRemoved(name));
  }

  Future<void> _onTakeBack() async {
    final texts = CommunityAdminLocalizations.of(context);
    final core = CoreScope.of(context);
    final (id, user, onOut) = (_communityId, _userId, widget.onOut);
    final sure = await confirm(
      context,
      title: texts.adminTakeBackSure(_name),
      text: texts.adminTakeBackText,
      confirmLabel: texts.adminTakeBack,
      danger: true,
    );
    if (!sure) return;
    _row = 'takeBack';
    final isTaken = await _change.run(
      () => withCommunity(
        core,
        id,
        (community) => community.removeMember(userId: user),
      ),
    );
    if (isTaken) onOut(texts.adminTakenBack);
  }

  /// Why [MemberActions] could not take somebody out.
  static String _outErrorText(BuildContext context, UsirError error) =>
      error.kind == ErrorKind.notFound
      ? CommunityAdminLocalizations.of(context).adminErrorLeft
      : changeErrorText(context, error);

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final member = widget.member;
    bool may(MemberAction action) => member.actions.contains(action);
    // The core library offers the same for everybody who is not muted.
    final muted = _isMuted && may(MemberAction.unmute);
    final rows = [
      if (muted)
        (
          name: 'unmute',
          title: texts.adminUnmute,
          text: null,
          danger: false,
          onTap: _onUnmute,
        ),
      if (may(MemberAction.mute))
        (
          name: 'mute',
          title: muted ? texts.adminMuteAgain : texts.adminMute,
          text: null,
          danger: false,
          onTap: _onMute,
        ),
      if (may(MemberAction.makeAdmin))
        (
          name: 'makeAdmin',
          title: texts.adminMakeAdmin,
          text: null,
          danger: false,
          onTap: _onMakeAdmin,
        ),
      if (may(MemberAction.revokeAdmin))
        (
          name: 'revokeAdmin',
          title: texts.adminRevoke,
          text: null,
          danger: false,
          onTap: _onRevoke,
        ),
      if (may(MemberAction.remove))
        member.invited
            ? (
                name: 'takeBack',
                title: texts.adminTakeBack,
                text: null,
                danger: true,
                onTap: _onTakeBack,
              )
            : (
                name: 'remove',
                title: texts.adminRemove,
                text: may(MemberAction.ban) ? texts.adminRemoveRowText : null,
                danger: true,
                onTap: _onRemove,
              ),
    ];
    if (member.userId == null || rows.isEmpty) return const SizedBox.shrink();
    return ListenableBuilder(
      listenable: _change,
      builder: (context, _) {
        final waits = widget.readOnly || _change.running;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Gaps.m,
          children: [
            Section(
              title: texts.adminMemberManage,
              children: [
                for (final row in rows)
                  SectionRow(
                    key: Key('member.${row.name}'),
                    title: row.title,
                    subtitle: row.text,
                    danger: row.danger && !waits,
                    trailing: _change.running && row.name == _row
                        ? const SizedBox.square(
                            dimension: 20,
                            child: CircularProgressIndicator(strokeWidth: 2),
                          )
                        : null,
                    opens: false,
                    onTap: waits ? null : row.onTap,
                  ),
              ],
            ),
            if (_change.error != null)
              ChangeOutcome(
                community: widget.community,
                parts: const {CommunityPart.mute, CommunityPart.admins},
                action: _change,
                describe: _outErrorText,
              ),
          ],
        );
      },
    );
  }
}

/// For how long somebody can be muted, from now on.
const muteLengths = [
  Duration(minutes: 10),
  Duration(hours: 1),
  Duration(hours: 12),
  Duration(days: 1),
  Duration(days: 7),
  Duration(days: 30),
];
