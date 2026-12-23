// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_value.dart';
import '../communities/l10n/communities_localizations.dart';
import 'l10n/community_admin_localizations.dart';

/// Does something to somebody that the user may give a reason for, such as
/// turning down an application. Once that went through it closes with whether
/// the user chose the [further] action in its place.
class ReasonPage extends StatefulWidget {
  const ReasonPage({
    super.key,
    required this.heading,
    required this.intro,
    required this.action,
    required this.onSend,
    this.further,
    required this.describe,
  });

  /// What the user is about to do, and to whom.
  final String heading;

  /// What comes of it.
  final String intro;

  /// The name of the button that does it.
  final String action;

  /// Does it, for the reason that the user gave, if any.
  final Future<void> Function(UsirApp core, String? reason) onSend;

  /// What the user can do in its place, which goes further.
  final FurtherAction? further;

  /// Why it did not work.
  final String Function(BuildContext context, UsirError error) describe;

  /// The longest reason that the core library takes, in characters without
  /// the white space around it.
  static const maxLength = 500;

  @override
  State<ReasonPage> createState() => _ReasonPageState();
}

/// Something that goes further than the action of a [ReasonPage] and takes
/// its place once the user ticks it, such as banning somebody and not only
/// turning them down.
class FurtherAction {
  const FurtherAction({
    required this.title,
    required this.text,
    required this.action,
    required this.onSend,
  });

  /// Bans the account [userId] from the community [communityId]. [action] is
  /// the name of the button.
  FurtherAction.ban(
    BuildContext context, {
    required String communityId,
    required String userId,
    required this.action,
  }) : title = CommunityAdminLocalizations.of(context).adminAlsoBan,
       text = CommunityAdminLocalizations.of(context).adminAlsoBanText,
       onSend = ((core, reason) => withCommunity(
         core,
         communityId,
         (community) => community.ban(userId: userId, reason: reason),
       ));

  /// What the tick stands for.
  final String title;

  /// What comes of it.
  final String text;

  /// The name of the button while it is ticked.
  final String action;

  /// Does it, for the reason that the user gave, if any.
  final Future<void> Function(UsirApp core, String? reason) onSend;
}

class _ReasonPageState extends State<ReasonPage> {
  final _reason = TextEditingController();
  final _send = UserAction();
  bool _goesFurther = false;

  FurtherAction? get _further => _goesFurther ? widget.further : null;

  @override
  void dispose() {
    _reason.dispose();
    _send.dispose();
    super.dispose();
  }

  String get _text => _reason.text.trim();

  bool get _isTooLong => _text.runes.length > ReasonPage.maxLength;

  Future<void> _onSend() async {
    final core = CoreScope.of(context);
    final reason = _text;
    final further = _further;
    final sent = await _send.run(
      () => (further?.onSend ?? widget.onSend)(
        core,
        reason.isEmpty ? null : reason,
      ),
    );
    if (sent && mounted) closePageOf(context, further != null);
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_reason, _send]),
      builder: (context, _) => StepPage(
        heading: widget.heading,
        intro: widget.intro,
        actions: [
          UsirButton(
            key: const Key('reason.send'),
            label: _further?.action ?? widget.action,
            danger: true,
            busy: _send.running,
            onPressed: _isTooLong ? null : _onSend,
          ),
        ],
        children: [
          TextField(
            key: const Key('reason.field'),
            controller: _reason,
            enabled: !_send.running,
            minLines: 3,
            maxLines: 6,
            decoration: InputDecoration(
              labelText: texts.adminReason,
              alignLabelWithHint: true,
              helperText: texts.adminReasonSeen,
              helperMaxLines: 3,
              errorText: _isTooLong
                  ? CommunitiesLocalizations.of(context)
                        .communitiesTooLong(ReasonPage.maxLength)
                  : null,
            ),
            onChanged: (_) => _send.clear(),
          ),
          if (widget.further case final further?)
            Section(
              children: [
                CheckRow(
                  key: const Key('reason.further'),
                  title: further.title,
                  subtitle: further.text,
                  value: _goesFurther,
                  onChanged: _send.running
                      ? null
                      : (further) => setState(() => _goesFurther = further),
                ),
              ],
            ),
          if (_send.error case final error?)
            ErrorNotice(error: error, text: widget.describe(context, error)),
        ],
      ),
    );
  }
}
