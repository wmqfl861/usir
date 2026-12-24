// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../messages/l10n/messages_localizations.dart';
import '../messages/verify_in_person_page.dart';
import 'invite_runs.dart';
import 'l10n/community_admin_localizations.dart';

/// The core library's error codes of invitations
/// (`core/usir-ffi/src/api/community.rs`, "Who gets the earlier messages"
/// and `Community::invite`).
abstract final class InviteErrorCodes {
  /// This phone knows another encryption identity of the account; the user
  /// can confirm the one it has now.
  static const identityChanged = 'USIR_COMMUNITY_IDENTITY_CHANGED';

  /// This phone lost whom its private chat with the account was with; the
  /// user can confirm the identity.
  static const identityNoRecord = 'USIR_COMMUNITY_IDENTITY_NO_RECORD';

  /// The account has no encryption identity yet.
  static const identityNotSetUp = 'USIR_COMMUNITY_IDENTITY_NOT_SET_UP';

  /// The account seems to be renewing its encryption identity.
  static const identityUpdating = 'USIR_COMMUNITY_IDENTITY_UPDATING';

  /// Nothing proves the encryption identity of a key identity.
  static const identityUnproven = 'USIR_COMMUNITY_IDENTITY_UNPROVEN';

  /// The encryption identity of a key identity fails its check.
  static const identityWarning = 'USIR_COMMUNITY_IDENTITY_WARNING';

  /// The account is a member already.
  static const alreadyMember = 'USIR_COMMUNITY_ALREADY_MEMBER';

  /// The account is banned from the community.
  static const banned = 'USIR_COMMUNITY_BANNED';

  /// The day's budget for handing over earlier messages is spent.
  static const budgetSpent = 'M_TOO_LARGE';

  /// The application, the member or the account is not there.
  static const notFound = 'USIR_CLIENT_NOT_FOUND';
}

/// What keeps somebody from being invited: what to say about it, and what
/// helps.
class InviteProblem {
  const InviteProblem._({
    this.tone = Tone.info,
    this.title,
    required this.text,
    this.canConfirm = false,
    this.canVerify = false,
    this.canRetry = false,
    this.goesOn = false,
    this.pause,
  });

  /// What [error] means for an invitation of [kind].
  factory InviteProblem.of(
    BuildContext context,
    InviteKind kind,
    UsirError error,
  ) {
    final texts = CommunityAdminLocalizations.of(context);
    final contacts = MessagesLocalizations.of(context);
    return switch (error.code) {
      InviteErrorCodes.identityChanged => InviteProblem._(
        tone: Tone.warning,
        title: contacts.messagesContactReset,
        text: texts.adminIdentityChangedText,
        canConfirm: true,
        canVerify: true,
      ),
      InviteErrorCodes.identityNoRecord => InviteProblem._(
        tone: Tone.warning,
        title: contacts.messagesContactUnconfirmed,
        text: texts.adminIdentityLostText,
        canConfirm: true,
        canVerify: true,
      ),
      InviteErrorCodes.identityNotSetUp => InviteProblem._(
        title: contacts.messagesContactNotSetUp,
        text: texts.adminIdentityNotSetUpText,
        canRetry: true,
      ),
      InviteErrorCodes.identityUpdating => InviteProblem._(
        title: contacts.messagesContactUpdating,
        text: texts.adminIdentityUpdatingText,
        canRetry: true,
      ),
      InviteErrorCodes.identityUnproven => InviteProblem._(
        tone: Tone.warning,
        title: contacts.messagesContactUnproven,
        text:
            '${contacts.messagesContactUnprovenText}\n'
            '${contacts.messagesContactUnprovenAsk}',
        canVerify: true,
        canRetry: true,
      ),
      InviteErrorCodes.identityWarning => InviteProblem._(
        tone: Tone.danger,
        title: contacts.messagesContactNotRight,
        text: texts.adminIdentityRefusedText,
        canVerify: true,
      ),
      InviteErrorCodes.alreadyMember => InviteProblem._(
        text: texts.adminIsMember,
      ),
      InviteErrorCodes.banned => InviteProblem._(
        tone: Tone.warning,
        text: texts.adminErrorBanned,
      ),
      InviteErrorCodes.notFound => InviteProblem._(
        text: switch (kind) {
          InviteKind.approval => texts.adminApplicationGone,
          InviteKind.invitation => texts.adminErrorNobody,
          InviteKind.completion => texts.adminErrorLeft,
        },
      ),
      // The server of the account, not the one of the community.
      UsirErrorCodes.governanceServerBlocked => InviteProblem._(
        tone: Tone.warning,
        text: texts.adminErrorServerBlocked,
      ),
      InviteErrorCodes.budgetSpent => InviteProblem._(
        tone: Tone.warning,
        text: texts.adminErrorBudget,
        goesOn: true,
        pause: texts.adminErrorBudget,
      ),
      UsirErrorCodes.communityLimitExceeded => InviteProblem._(
        tone: Tone.warning,
        text: communityErrorText(context, error),
        canRetry: true,
      ),
      _ => InviteProblem._(
        tone: Tone.danger,
        text: memberErrorText(context, error),
        canRetry: error.kind != ErrorKind.forbidden,
        goesOn: error.kind != ErrorKind.forbidden,
      ),
    };
  }

  /// How serious it is.
  final Tone tone;

  /// The point of it, where a sentence is not enough.
  final String? title;

  /// What is wrong, and what the user can do.
  final String text;

  /// Whether the user can say that the identity is theirs all the same.
  final bool canConfirm;

  /// Whether scanning the code on their phone in person puts an end to it.
  final bool canVerify;

  /// Whether the same may work later.
  final bool canRetry;

  /// Whether this phone goes on by itself with the invitations into the
  /// channels that are left.
  final bool goesOn;

  /// Why it takes a while until this phone goes on, where there is more to
  /// say than that it does. What to do about other problems is not for the
  /// user then.
  final String? pause;

  /// Whether the user can do something about it.
  bool get canHelp => canConfirm || canVerify || canRetry;
}

/// Shows an [InviteProblem] and lets the user do something about it.
class InviteProblemCard extends StatefulWidget {
  const InviteProblemCard({
    super.key,
    required this.problem,
    required this.communityId,
    required this.userId,
    this.name,
    required this.onAgain,
  });

  /// What is wrong.
  final InviteProblem problem;

  /// The community.
  final String communityId;

  /// Who is not invited.
  final String userId;

  /// What the user knows them by.
  final String? name;

  /// Invites them again.
  final VoidCallback onAgain;

  @override
  State<InviteProblemCard> createState() => _InviteProblemCardState();
}

class _InviteProblemCardState extends State<InviteProblemCard> {
  final _confirm = UserAction();

  @override
  void dispose() {
    _confirm.dispose();
    super.dispose();
  }

  Future<void> _onConfirm() async {
    final contacts = MessagesLocalizations.of(context);
    final core = CoreScope.of(context);
    final sure = await confirm(
      context,
      title: contacts.messagesContactConfirmTitle,
      text: CommunityAdminLocalizations.of(context).adminConfirmText,
      confirmLabel: contacts.messagesContactConfirm,
    );
    if (!sure) return;
    final confirmed = await _confirm.run(
      () => withCommunity(
        core,
        widget.communityId,
        (community) => community.confirmIdentity(userId: widget.userId),
      ),
    );
    if (!mounted) return;
    switch (_confirm.error?.code) {
      case null when !confirmed:
        break;
      // It is another one again by now, or there is nothing to confirm any
      // more. Asking for the same again says how things stand.
      case null ||
          InviteErrorCodes.identityChanged ||
          InviteErrorCodes.notFound:
        widget.onAgain();
    }
  }

  @override
  Widget build(BuildContext context) {
    final problem = widget.problem;
    return ListenableBuilder(
      listenable: _confirm,
      builder: (context, _) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.m,
        children: [
          NoticeCard(
            tone: problem.tone,
            title: problem.title,
            text: problem.text,
            announce: true,
            actions: [
              if (problem.canVerify)
                VerifyButton(
                  contact: ContactRef.user(userId: widget.userId),
                  name: widget.name,
                  userId: widget.userId,
                  onVerified: widget.onAgain,
                ),
              if (problem.canConfirm)
                UsirButton(
                  key: const Key('invite.confirm'),
                  label: MessagesLocalizations.of(context)
                      .messagesContactConfirm,
                  rank: ButtonRank.plain,
                  expand: false,
                  busy: _confirm.running,
                  onPressed: _onConfirm,
                ),
              if (problem.canRetry)
                UsirButton(
                  key: const Key('invite.retry'),
                  label: CommonLocalizations.of(context).commonRetry,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: widget.onAgain,
                ),
            ],
          ),
          if (_confirm.error case final error?) ErrorNotice(error: error),
        ],
      ),
    );
  }
}
