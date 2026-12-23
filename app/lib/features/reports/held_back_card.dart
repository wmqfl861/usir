// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/reports.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../community_admin/invite_problem.dart';
import '../messages/l10n/messages_localizations.dart';
import '../messages/verify_in_person_page.dart';
import 'l10n/reports_localizations.dart';
import 'report_texts.dart';

/// Whether the user can say of somebody whom a report did not go to for
/// [error] that it is them all the same.
bool canConfirmRecipient(UsirError error) =>
    error.code == InviteErrorCodes.identityChanged ||
    error.code == InviteErrorCodes.identityNoRecord;

/// Says that a report of the user's did not go to one of its recipients,
/// because this phone cannot be sure who they are, and lets the user do
/// something about it.
class HeldBackCard extends StatefulWidget {
  const HeldBackCard({
    super.key,
    required this.communityId,
    required this.person,
    required this.error,
  });

  /// The community.
  final String communityId;

  /// Who does not get the report.
  final ReportPerson person;

  /// Why, as in [ReportDelivery_HeldBack.error].
  final UsirError error;

  @override
  State<HeldBackCard> createState() => _HeldBackCardState();
}

class _HeldBackCardState extends State<HeldBackCard> {
  final _confirm = UserAction();

  @override
  void dispose() {
    _confirm.dispose();
    super.dispose();
  }

  Future<void> _onConfirm() async {
    final contacts = MessagesLocalizations.of(context);
    final sure = await confirm(
      context,
      title: contacts.messagesContactConfirmTitle,
      text: ReportsLocalizations.of(context).reportsConfirmText,
      confirmLabel: contacts.messagesContactConfirm,
    );
    if (sure) await _onSure();
  }

  /// The user is sure of them: the report goes out right away.
  Future<void> _onSure() async {
    if (!mounted) return;
    final core = CoreScope.of(context);
    await _confirm.run(
      () => withCommunity(
        core,
        widget.communityId,
        (community) => community.confirmRecipient(handle: widget.person.handle),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _confirm,
    builder: (context, _) => _card(context),
  );

  Widget _card(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final person = widget.person;
    final canConfirm = canConfirmRecipient(widget.error);
    final (tone, text, canVerify) = switch (widget.error.code) {
      InviteErrorCodes.identityChanged => (
        Tone.warning,
        texts.reportsIdentityChanged,
        true,
      ),
      InviteErrorCodes.identityNoRecord => (
        Tone.warning,
        texts.reportsIdentityLost,
        true,
      ),
      InviteErrorCodes.identityNotSetUp => (
        Tone.info,
        texts.reportsIdentityNotSetUp,
        false,
      ),
      InviteErrorCodes.identityUpdating => (
        Tone.info,
        texts.reportsIdentityUpdating,
        false,
      ),
      InviteErrorCodes.identityUnproven => (
        Tone.warning,
        texts.reportsIdentityUnproven,
        true,
      ),
      InviteErrorCodes.identityWarning => (
        Tone.danger,
        texts.reportsIdentityWarning,
        true,
      ),
      _ => (Tone.warning, reportErrorText(context, widget.error), false),
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.m,
      children: [
        NoticeCard(
          tone: tone,
          title: texts.reportsHeldBackFrom(
            memberName(context, person.displayName),
          ),
          text: text,
          actions: [
            if (canVerify)
              VerifyButton(
                contact: ContactRef.member(
                  communityId: widget.communityId,
                  memberId: person.handle,
                ),
                name: person.displayName,
                userId: person.userId,
                // What cannot be confirmed goes out by itself.
                onVerified: canConfirm ? _onSure : () {},
              ),
            if (canConfirm)
              UsirButton(
                key: Key('report.confirm.${person.handle}'),
                label: MessagesLocalizations.of(context).messagesContactConfirm,
                rank: ButtonRank.plain,
                expand: false,
                busy: _confirm.running,
                onPressed: _onConfirm,
              ),
          ],
        ),
        if (_confirm.error case final error?)
          ErrorNotice(
            error: error,
            text: switch (error.code) {
              InviteErrorCodes.identityChanged => texts.reportsChangedAgain,
              InviteErrorCodes.notFound => texts.reportsConfirmLater,
              _ => reportErrorText(context, error),
            },
          ),
      ],
    );
  }
}
