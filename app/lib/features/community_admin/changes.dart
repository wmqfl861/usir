// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import 'l10n/community_admin_localizations.dart';

/// Asks the server of the community [id] for [change] and waits until it has
/// applied that ([Community.change]). Throws [unconfirmed] when it has not
/// said so in time: the change is on its way then, and does not show yet.
Future<void> changeCommunity(UsirApp core, String id, CommunityChange change) =>
    withCommunity(core, id, (community) async {
      final effect = await community.change(change: change);
      if (effect == ChangeEffect.unconfirmed) throw unconfirmed;
    });

/// What [changeCommunity] throws for a change that the community's server
/// has not confirmed. Nothing went wrong so far: [ChangeOutcome] says how
/// things stand.
const unconfirmed = UsirError(
  kind: ErrorKind.unavailable,
  code: 'USIR_APP_UNCONFIRMED',
  message: "the community's server has not confirmed the change",
);

/// Why a change of a community did not go through.
String changeErrorText(BuildContext context, UsirError error) {
  final texts = CommunityAdminLocalizations.of(context);
  return switch (error) {
    UsirError(
      code: UsirErrorCodes.communityLimitExceeded,
      params: ErrorParams(limit: 'muted_members', :final max?),
    ) =>
      texts.adminLimitMuted(max),
    UsirError(
      code: UsirErrorCodes.communityLimitExceeded,
      params: ErrorParams(limit: 'channels', :final max?),
    ) =>
      texts.adminLimitChannels(max),
    UsirError(code: UsirErrorCodes.communityUnsupportedChange) =>
      texts.adminErrorUnsupported,
    UsirError(code: UsirErrorCodes.communityInvalidMuteTarget) =>
      texts.adminErrorMuteTarget,
    UsirError(code: UsirErrorCodes.communityInvalidState) =>
      texts.adminErrorRefused,
    _ => memberErrorText(context, error),
  };
}

/// What came of the last change that the user made to a community, for as
/// long as it does not show in the community itself: why it did not go
/// through, or that the community's server has still to confirm it.
class ChangeOutcome extends StatelessWidget {
  const ChangeOutcome({
    super.key,
    required this.community,
    required this.parts,
    required this.action,
    this.describe = changeErrorText,
  });

  /// The community.
  final CommunityView community;

  /// What the change was about, or can have been.
  final Set<CommunityPart> parts;

  /// The change.
  final UserAction action;

  /// Why it did not go through.
  final String Function(BuildContext context, UsirError error) describe;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: action,
    builder: (context, _) => switch (action.error) {
      null => const SizedBox.shrink(),
      final error when error.code != unconfirmed.code => ErrorNotice(
        error: error,
        text: describe(context, error),
      ),
      _ => switch (_rejections(community, parts)) {
        [final rejection, ...] => _RejectionNotice(rejection),
        [] => NoticeCard(
          tone: Tone.warning,
          text: CommunityAdminLocalizations.of(context).adminUnconfirmed,
          announce: true,
        ),
      },
    },
  );
}

/// A notice for every change that the server of [community] rejected after
/// the app had stopped waiting for it. The core library keeps them until the
/// user changes the same thing again.
List<Widget> rejectionNotices(CommunityView community) => [
  for (final rejection in _rejections(community, {...CommunityPart.values}))
    _RejectionNotice(rejection),
];

List<CommunityHint_ChangeRejected> _rejections(
  CommunityView community,
  Set<CommunityPart> parts,
) => [
  for (final hint in community.hints)
    if (hint is CommunityHint_ChangeRejected && parts.contains(hint.about))
      hint,
];

class _RejectionNotice extends StatelessWidget {
  const _RejectionNotice(this.rejection);

  final CommunityHint_ChangeRejected rejection;

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return NoticeCard(
      key: Key('rejected.${rejection.about.name}'),
      tone: Tone.danger,
      title: texts.adminNotChanged(rejection.about.name),
      text: texts.adminNotChangedWhy(rejection.reason.name),
      announce: true,
    );
  }
}

/// A switch in a [Section] for something that the owner or an admin of
/// [community] decides. It moves at once, and moves back when the change did
/// not go through, or when the community's server has not confirmed it: then
/// it is not in effect.
class CommunitySwitch extends StatefulWidget {
  const CommunitySwitch({
    super.key,
    required this.community,
    required this.part,
    required this.title,
    this.subtitle,
    required this.value,
    required this.change,
    required this.readOnly,
  });

  /// The community.
  final CommunityView community;

  /// What the change is about.
  final CommunityPart part;

  /// What it turns on.
  final String title;

  /// What that means.
  final String? subtitle;

  /// Whether it is on in the community.
  final bool value;

  /// The change that turns it on or off.
  final CommunityChange Function(bool value) change;

  /// Whether nothing can be changed now.
  final bool readOnly;

  @override
  State<CommunitySwitch> createState() => _CommunitySwitchState();
}

class _CommunitySwitchState extends State<CommunitySwitch> {
  final _change = UserAction();

  /// What the user wants, until the community is that way or the change did
  /// not go through.
  bool? _wanted;

  @override
  void didUpdateWidget(CommunitySwitch oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_wanted == widget.value) _wanted = null;
    // What was wrong is over, or what had to be confirmed is.
    if (oldWidget.value != widget.value) _change.clear();
  }

  @override
  void dispose() {
    _change.dispose();
    super.dispose();
  }

  Future<void> _set(bool value) async {
    if (_change.running || value == (_wanted ?? widget.value)) return;
    final core = CoreScope.of(context);
    setState(() => _wanted = value);
    final changed = await _change.run(
      () => changeCommunity(
        core,
        widget.community.communityId,
        widget.change(value),
      ),
    );
    // Otherwise the community itself brings the new value, a moment before
    // this or after it.
    if (!changed && mounted) setState(() => _wanted = null);
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SwitchRow(
        title: widget.title,
        subtitle: widget.subtitle,
        value: _wanted ?? widget.value,
        onChanged: widget.readOnly ? null : _set,
      ),
      ListenableBuilder(
        listenable: _change,
        builder: (context, _) => _change.error == null
            ? const SizedBox.shrink()
            : Padding(
                padding: const EdgeInsets.fromLTRB(Gaps.l, 0, Gaps.l, Gaps.m),
                child: ChangeOutcome(
                  community: widget.community,
                  parts: {widget.part},
                  action: _change,
                ),
              ),
      ),
    ],
  );
}
