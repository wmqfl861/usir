// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../backup/transfer_page.dart';
import '../common/common.dart';
import '../recovery/l10n/recovery_localizations.dart';
import '../recovery/recovery_page.dart';
import 'l10n/account_localizations.dart';
import 'read_only_page.dart';

/// Opens the [RepairPage]. It stays in front when the first page below it
/// becomes another one: the history can be opened again, or not at all.
Future<void> openRepair(BuildContext context) =>
    openOverFirstPage<void>(context, const RepairPage(), stays: true);

/// Saves what can still be read of the message history on this phone, a part
/// of which is damaged, and says what was lost: once that is done, and when
/// the user has not seen it the last time.
class RepairPage extends StatefulWidget {
  const RepairPage({super.key});

  @override
  State<RepairPage> createState() => _RepairPageState();
}

class _RepairPageState extends State<RepairPage> {
  final _repair = UserTask();

  @override
  void dispose() {
    _repair
      ..stop()
      ..dispose();
    super.dispose();
  }

  Future<void> _go() => _repair.run(() async {
    final task = await CoreScope.of(context).auth().repairArchive();
    // Whoever has left the page would not see that nothing works meanwhile.
    if (!mounted) return task.cancel();
    await _repair.follow(
      task.wait(),
      progress: task.progress(),
      stop: task.cancel,
    );
  });

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.auth().archiveState(),
    builder: (context, archive) => CoreValue(
      stream: (core) => core.sessionState(),
      builder: (context, session) => ListenableBuilder(
        listenable: _repair,
        builder: (context, _) {
          if (_repair.isUnderWay) return _underWay(context);
          if (archive == null || session == null) {
            return const Scaffold(body: PageLoading());
          }
          return archive.damaged
              ? _before(context, session)
              : _Repaired(
                  lost: archive.lost,
                  logInAgain: session.reason == SessionReason.logInAgain,
                );
        },
      ),
    ),
  );

  Widget _underWay(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    return TransferPage.ofTask(
      _repair,
      heading: texts.accountRepair,
      line: ProgressLine(label: texts.accountRepairing, value: _repair.part),
    );
  }

  /// What the user has to know before.
  Widget _before(BuildContext context, SessionState session) => CoreValue(
    stream: (core) => core.security().securityState(),
    builder: (context, security) {
      final texts = AccountLocalizations.of(context);
      final isKey = security?.keyIdentity ?? false;
      final mayBeLoggedIn =
          session.isLoggedIn ||
          session.phase == SessionPhase.archiveUnavailable;
      return StepPage(
        heading: texts.accountRepair,
        intro: texts.accountRepairIntro,
        actions: [
          UsirButton(
            key: const Key('repair.go'),
            label: texts.accountRepairGo,
            busy: _repair.running,
            onPressed: _go,
          ),
        ],
        children: [
          Section(
            children: [
              SectionRow(
                leading: const Icon(Icons.comments_disabled_outlined),
                title: texts.accountRepairLost,
                subtitle: texts.accountRepairLostText,
              ),
              SectionRow(
                leading: const Icon(Icons.hourglass_empty),
                title: texts.accountRepairRests,
                subtitle: texts.accountRepairRestsText(
                  mayBeLoggedIn ? 'here' : 'none',
                ),
              ),
              if (mayBeLoggedIn)
                SectionRow(
                  leading: const Icon(Icons.login),
                  title: texts.accountRepairLogIn,
                  subtitle: texts.accountRepairLogInText(
                    isKey ? 'key' : 'other',
                  ),
                ),
            ],
          ),
          if (session.isLoggedIn &&
              !isKey &&
              security?.recovery == RecoveryState.missing)
            _noRecovery(context, texts),
          ActionError(action: _repair, describe: _describe),
        ],
      );
    },
  );

  /// Nothing but a recovery key helps when the keys on this phone are damaged
  /// as well.
  static Widget _noRecovery(BuildContext context, AccountLocalizations texts) =>
      NoticeCard(
        tone: Tone.warning,
        title: texts.accountRepairNoRecovery,
        text: texts.accountRepairNoRecoveryText,
        actions: [
          UsirButton(
            key: const Key('repair.recovery'),
            label: RecoveryLocalizations.of(context).recoveryHeading,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: () => openPage<void>(
              context,
              const ChangeRecoveryPage(has: RecoveryState.missing),
            ),
          ),
        ],
      );

  static String _describe(BuildContext context, UsirError error) {
    final texts = AccountLocalizations.of(context);
    return switch (error.code) {
      CoreErrorCodes.timeout => texts.accountRepairSuspended,
      CoreErrorCodes.archiveStorageFull => texts.accountRepairNoSpace,
      CoreErrorCodes.archiveUnreadable => texts.accountRepairNothing,
      _ when error.kind == ErrorKind.notFound => texts.accountRepairNothing,
      _ => errorText(context, error),
    };
  }
}

/// What became of the history. The user has seen it once they leave.
class _Repaired extends StatefulWidget {
  const _Repaired({required this.lost, required this.logInAgain});

  final ArchiveLosses? lost;

  /// Whether the login of this phone was lost as well.
  final bool logInAgain;

  @override
  State<_Repaired> createState() => _RepairedState();
}

class _RepairedState extends State<_Repaired> {
  AuthApi? _auth;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _auth ??= CoreScope.of(context).auth();
  }

  @override
  void dispose() {
    // Should that fail, the app says it once more.
    if (widget.lost != null) _auth!.markLossesSeen().ignore();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final ArchiveLosses(:messages, :settings) =
        widget.lost ?? const ArchiveLosses(messages: 0, settings: false);
    return StepPage(
      heading: texts.accountRepaired,
      intro: messages == 0
          ? texts.accountRepairedAll
          : texts.accountRepairedLost(messages),
      actions: [
        if (widget.logInAgain)
          UsirButton(
            key: const Key('repair.logIn'),
            label: texts.accountLogInAgain,
            onPressed: () => replacePage<void>(context, const ReadOnlyPage()),
          )
        else
          UsirButton(
            key: const Key('repair.done'),
            label: CommonLocalizations.of(context).commonDone,
            onPressed: () => closePage(context),
          ),
      ],
      children: [
        if (settings)
          NoticeCard(
            title: texts.accountRepairedSettings,
            text: texts.accountRepairedSettingsText,
          ),
        if (widget.logInAgain)
          NoticeCard(
            title: texts.accountLogInAgainHeading,
            text: texts.accountRepairedLogIn,
          ),
      ],
    );
  }
}
