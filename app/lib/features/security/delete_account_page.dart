// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/l10n/account_localizations.dart';
import '../account/reauth.dart';
import '../backup/backup_first.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import '../communities/community_page.dart';
import '../communities/community_parts.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import 'account_deleted_page.dart';
import 'l10n/security_localizations.dart';
import 'messages_here.dart';

/// Deletes the account for good, after saying what that means and what it
/// does not undo.
class DeleteAccountPage extends StatefulWidget {
  const DeleteAccountPage({super.key});

  @override
  State<DeleteAccountPage> createState() => _DeleteAccountPageState();
}

class _DeleteAccountPageState extends State<DeleteAccountPage> {
  static const double _avatarSize = 40;

  final _delete = UserAction();
  bool _keep = true;

  @override
  void dispose() {
    _delete.dispose();
    super.dispose();
  }

  Future<void> _onDelete(SecurityState state) async {
    final auth = CoreScope.of(context).auth();
    // The app closes this page when the account goes, if its messages do.
    final navigator = Navigator.of(context);
    final keep = _keep;
    if (state.keyIdentity && !await _isSure()) return;
    LoginIdentity? login;
    Reauth? reauth;
    final went = await _delete.run(() async {
      login = await auth.loginIdentity();
      reauth = await auth.deleteAccount(keepMessages: keep);
    });
    if (!went) return;
    if (reauth case final reauth?) {
      if (!mounted || !await _verify(reauth)) return;
    }
    if (!navigator.mounted) return;
    await openOverFirstPage<void>(
      navigator.context,
      AccountDeletedPage(kept: keep, withApple: login is LoginIdentity_Apple),
      stays: true,
    );
  }

  /// For a key identity nothing else stands between whoever holds this phone
  /// and the end of the account.
  Future<bool> _isSure() async {
    final texts = SecurityLocalizations.of(context);
    final isOwner = await confirmOwner(context, reason: texts.securityDelete);
    if (!isOwner || !mounted) return false;
    final sure = await confirm(
      context,
      title: texts.securityDeleteSure,
      text: texts.securityDeleteSureText,
      confirmLabel: texts.securityDelete,
      danger: true,
    );
    return sure && mounted;
  }

  Future<bool> _verify(Reauth reauth) {
    final texts = SecurityLocalizations.of(context);
    return verifyAgain(
      context,
      reauth: reauth,
      texts: ReauthTexts(
        heading: texts.securityDelete,
        intro: texts.securityDeleteVerify,
        action: texts.securityDelete,
        describe: _describe,
        guardIntro: texts.securityDeleteGuard,
        guardForgotten: texts.securityDeleteGuardForgot,
      ),
    );
  }

  static String? _describe(BuildContext context, UsirError error) {
    final texts = SecurityLocalizations.of(context);
    if (error.code != UsirErrorCodes.authOwnsCommunities) return null;
    return switch (error.params?.count) {
      null => texts.securityDeleteOwnsError,
      final count => [
        texts.securityDeleteOwns(count),
        texts.securityDeleteOwnsText,
      ].join('\n'),
    };
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, state) => CommunitiesValue(
        builder: (context, communities) => ListenableBuilder(
          listenable: _delete,
          builder: (context, _) => _page(context, session, state, [
            ...?communities?.where(_isOwned),
          ]),
        ),
      ),
    ),
  );

  static bool _isOwned(CommunityView community) =>
      community.role == CommunityRole.owner &&
      community.state is! CommunityState_Dissolved;

  Widget _page(
    BuildContext context,
    SessionState? session,
    SecurityState? state,
    List<CommunityView> owned,
  ) {
    final texts = SecurityLocalizations.of(context);
    final accountTexts = AccountLocalizations.of(context);
    final isSuspended = session?.isSuspended ?? false;
    return StepPage(
      heading: texts.securityDelete,
      intro: texts.securityDeleteText,
      actions: [
        UsirButton(
          key: const Key('delete.go'),
          label: texts.securityDelete,
          danger: true,
          busy: _delete.running,
          onPressed: state == null || owned.isNotEmpty
              ? null
              : () => _onDelete(state),
        ),
      ],
      children: [
        if (session?.suspension?.canAppeal ?? false)
          NoticeCard(
            key: const Key('delete.suspended'),
            tone: Tone.warning,
            title: accountTexts.accountSuspendedHeading,
            text: accountTexts.accountAppealKeep,
          ),
        if (owned.isNotEmpty) ...[
          NoticeCard(
            tone: Tone.warning,
            title: texts.securityDeleteOwns(owned.length),
            text: isSuspended
                ? texts.securityDeleteOwnsSuspended
                : texts.securityDeleteOwnsText,
          ),
          Section(
            children: [
              for (final community in owned)
                SectionRow(
                  key: Key('delete.owned.${community.communityId}'),
                  leading: CommunityAvatar.of(community, size: _avatarSize),
                  title: communityName(context, community.name),
                  onTap: () => openPage<void>(
                    context,
                    CommunityPage(communityId: community.communityId),
                  ),
                ),
            ],
          ),
        ],
        Section(
          title: texts.securityDeleteAfter,
          children: [
            SectionRow(
              leading: const Icon(Icons.logout),
              title: texts.securityDeleteLeaves,
              subtitle: texts.securityDeleteLeavesText,
            ),
            SectionRow(
              leading: const Icon(Icons.forum_outlined),
              title: texts.securityDeleteStays,
              subtitle: texts.securityDeleteStaysText,
            ),
            SectionRow(
              leading: const Icon(Icons.badge_outlined),
              title: texts.securityDeleteId,
              subtitle: texts.securityDeleteIdText(
                (state?.keyIdentity ?? false) ? 'key' : 'other',
              ),
            ),
          ],
        ),
        BackupFirst(text: BackupLocalizations.of(context).backupFirstDelete),
        MessagesHere(
          keep: _keep,
          keepText: texts.securityMessagesKeepDelete,
          onChanged: _delete.running
              ? null
              : (keep) => setState(() => _keep = keep),
        ),
        if (_delete.error case final error?)
          ErrorNotice(error: error, text: _describe(context, error)),
      ],
    );
  }
}
