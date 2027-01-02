// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/not_while_suspended_page.dart';
import '../common/common.dart';
import '../keys/key_texts.dart';
import '../keys/l10n/keys_localizations.dart';
import '../keys/replace_key_page.dart';
import '../security/alert_page.dart';
import 'l10n/recovery_localizations.dart';
import 'set_recovery_page.dart';

/// Gives the account new encryption keys, for when nothing brings over the
/// ones that it has, or somebody else may have them: says what that does,
/// has the user set up a new recovery key or password with it, and says what
/// is left to do afterwards. Closes with true once it is done.
///
/// The key of a key identity opens the new ones as well. Once somebody else is
/// known to have it, this leads to what helps instead: replacing the key. Its
/// profile says which ones count, so none of it works while the account is
/// suspended.
class ResetIdentityPage extends StatefulWidget {
  const ResetIdentityPage({super.key});

  @override
  State<ResetIdentityPage> createState() => _ResetIdentityPageState();
}

class _ResetIdentityPageState extends State<ResetIdentityPage> {
  final _reset = UserAction();
  bool _isDone = false;

  @override
  void dispose() {
    _reset.dispose();
    super.dispose();
  }

  Future<bool> _isOwner() => confirmOwner(
    context,
    reason: RecoveryLocalizations.of(context).recoveryReset,
  );

  /// [page] sets up the new recovery key or password, and does the rest.
  Future<void> _go(Widget page) async {
    if (!await _isOwner() || !mounted) return;
    final isDone = await openPage<bool>(context, page);
    if (isDone == true && mounted) setState(() => _isDone = true);
  }

  /// The key of a key identity opens the new encryption keys, too, and
  /// vouches for the user.
  Future<void> _goWithKey() async {
    if (!await _isOwner() || !mounted) return;
    final texts = RecoveryLocalizations.of(context);
    final security = CoreScope.of(context).security();
    final sure = await confirm(
      context,
      title: texts.recoveryResetSure,
      text: texts.recoveryResetSureText,
      confirmLabel: texts.recoveryResetGo,
      danger: true,
    );
    if (!sure) return;
    final isDone = await _reset.run(security.resetIdentity);
    if (isDone && mounted) setState(() => _isDone = true);
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, state) => session == null || state == null
          ? const Scaffold(body: PageLoading())
          : ListenableBuilder(
              listenable: _reset,
              builder: (context, _) =>
                  _page(context, state, isSuspended: session.isSuspended),
            ),
    ),
  );

  Widget _page(
    BuildContext context,
    SecurityState state, {
    required bool isSuspended,
  }) {
    if (_isDone) return _done(context, state);
    if (_reset.running) return _before(context, state);
    if (state.alerts.contains(SecurityAlert.keyLeaked)) {
      return const AlertPage(alert: SecurityAlert.keyLeaked);
    }
    if (isSuspended && state.keyIdentity) {
      return NotWhileSuspendedPage(
        heading: RecoveryLocalizations.of(context).recoveryReset,
      );
    }
    return _before(context, state);
  }

  Widget _before(BuildContext context, SecurityState state) {
    final texts = RecoveryLocalizations.of(context);
    final isKeyIdentity = state.keyIdentity;
    return PopScope(
      // Whoever leaves in between does not learn whether it is done.
      canPop: !_reset.running,
      child: StepPage(
        heading: texts.recoveryReset,
        intro: texts.recoveryResetText,
        actions: [
          if (isKeyIdentity)
            UsirButton(
              key: const Key('reset.go'),
              label: texts.recoveryResetGo,
              danger: true,
              busy: _reset.running,
              onPressed: _goWithKey,
            )
          else ...[
            UsirButton(
              key: const Key('reset.makeKey'),
              label: texts.recoveryMakeKey,
              onPressed: () => _go(const RecoveryKeyPage(startsOver: true)),
            ),
            UsirButton(
              key: const Key('reset.ownPassword'),
              label: texts.recoveryOwnPassword,
              rank: ButtonRank.secondary,
              onPressed: () =>
                  _go(const RecoveryPasswordPage(startsOver: true)),
            ),
          ],
        ],
        children: [
          if (isKeyIdentity)
            NoticeCard(
              tone: Tone.warning,
              title: texts.recoveryResetKeyTitle,
              text: texts.recoveryResetKeyText,
              actions: [
                UsirButton(
                  key: const Key('reset.replaceKey'),
                  label: KeysLocalizations.of(context).keysReplace,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: _reset.running
                      ? null
                      : () =>
                            replacePage<void>(context, const ReplaceKeyPage()),
                ),
              ],
            ),
          Section(
            title: texts.recoveryResetAfter,
            children: [
              _messages(texts, state),
              SectionRow(
                leading: const Icon(Icons.people_outline),
                title: texts.recoveryResetContacts,
                subtitle: texts.recoveryResetContactsText,
              ),
              if (!isKeyIdentity && state.recovery != RecoveryState.missing)
                SectionRow(
                  leading: const Icon(Icons.key_off_outlined),
                  title: texts.recoveryResetSecret,
                  subtitle: texts.recoveryResetSecretText,
                ),
            ],
          ),
          ActionError(action: _reset, describe: _whyNot),
        ],
      ),
    );
  }

  /// What becomes of the messages that the server keeps. A phone that has the
  /// present encryption keys takes them along. Without them, the key of a key
  /// identity opens what the server has kept for it, and nothing opens the
  /// messages of a regular account.
  static Widget _messages(RecoveryLocalizations texts, SecurityState state) =>
      state.encryption == EncryptionState.ready
      ? SectionRow(
          leading: const Icon(Icons.cloud_done_outlined),
          title: texts.recoveryResetMessagesStay,
        )
      : SectionRow(
          leading: const Icon(Icons.cloud_off_outlined),
          title: state.keyIdentity
              ? texts.recoveryResetMessagesMay
              : texts.recoveryResetMessages,
          subtitle: texts.recoveryResetMessagesText,
        );

  /// What went wrong. That the key was replaced before is the one thing that
  /// the core library does not support here.
  static String _whyNot(BuildContext context, UsirError error) =>
      error.code == 'USIR_CLIENT_UNSUPPORTED'
      ? RecoveryLocalizations.of(context).recoveryResetReplaced
      : storedKeyErrorText(context, error);

  Widget _done(BuildContext context, SecurityState state) {
    final texts = RecoveryLocalizations.of(context);
    return PageResult(
      result: true,
      child: StepPage(
        heading: texts.recoveryResetDone,
        intro: state.keyIdentity
            ? texts.recoveryResetDoneKeyText
            : texts.recoveryResetDoneText,
        actions: [
          UsirButton(
            key: const Key('reset.done'),
            label: CommonLocalizations.of(context).commonDone,
            onPressed: () => closePage(context, true),
          ),
        ],
        children: [
          NoticeCard(
            title: texts.recoveryResetTell,
            text: texts.recoveryResetTellText,
          ),
        ],
      ),
    );
  }
}
