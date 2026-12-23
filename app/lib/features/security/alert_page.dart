// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../backup/backup_file_page.dart';
import '../backup/export_backup_page.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import '../keys/account_backup.dart';
import '../keys/key_file_check_page.dart';
import '../keys/key_words_check_page.dart';
import '../keys/l10n/keys_localizations.dart';
import '../keys/replace_key_page.dart';
import 'intruder_page.dart';
import 'l10n/security_localizations.dart';
import 'log_out_page.dart';
import 'security_alerts.dart';

/// Something that happened to the security of the account: what it means,
/// and the way to what helps. What the user has read goes away with that,
/// and the rest only when it is settled.
class AlertPage extends StatelessWidget {
  const AlertPage({super.key, required this.alert});

  /// What happened.
  final SecurityAlert alert;

  @override
  Widget build(BuildContext context) => switch (alert) {
    SecurityAlert.keyLeaked => const _KeyLeakedPage(),
    SecurityAlert.identityReplaced => const _IdentityReplacedPage(),
    SecurityAlert.keyUnreadable => const _KeyUnreadablePage(),
    SecurityAlert.identityRebuilt ||
    SecurityAlert.oldKeyUsed ||
    SecurityAlert.earlierMessagesLost => _ReadOncePage(alert: alert),
    SecurityAlert.keyHistoryMissing => const _KeyHistoryPage(),
    SecurityAlert.updateNeeded => StepPage(
      heading: alertTitle(context, alert),
      intro: alertText(context, alert),
    ),
  };
}

/// Somebody else holds the key of the account.
class _KeyLeakedPage extends StatelessWidget {
  const _KeyLeakedPage();

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    return StepPage(
      heading: alertTitle(context, SecurityAlert.keyLeaked),
      intro: alertText(context, SecurityAlert.keyLeaked),
      actions: [
        UsirButton(
          key: const Key('alert.replaceKey'),
          label: KeysLocalizations.of(context).keysReplace,
          onPressed: () => replacePage<void>(context, const ReplaceKeyPage()),
        ),
      ],
      children: [
        NoticeCard(
          title: texts.securityAlertKeyLeakedYou,
          text: texts.securityAlertKeyLeakedYouText,
          actions: [
            UsirButton(
              key: const Key('alert.logOut'),
              label: texts.securityLogOut,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: () => openPage<void>(context, const LogOutPage()),
            ),
          ],
        ),
      ],
    );
  }
}

/// The account has other encryption keys than this phone; only the user
/// knows whether they put them there.
class _IdentityReplacedPage extends StatelessWidget {
  const _IdentityReplacedPage();

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    return CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, state) => StepPage(
        heading: alertTitle(context, SecurityAlert.identityReplaced),
        intro: alertText(context, SecurityAlert.identityReplaced),
        actions: [
          UsirButton(
            key: const Key('alert.notMe'),
            label: texts.securityAlertReplacedNotMe,
            onPressed: () => replacePage<void>(context, const IntruderPage()),
          ),
          UsirButton(
            key: const Key('alert.me'),
            label: texts.securityAlertReplacedMe,
            rank: ButtonRank.secondary,
            onPressed: () => tell(
              context,
              title: texts.securityAlertReplacedMeTitle,
              text: texts.securityAlertReplacedMeText(
                (state?.keyIdentity ?? false) ? 'key' : 'other',
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// This phone cannot read the key of the account, which only logging in
/// again with a backup puts right: without one the account would be lost.
class _KeyUnreadablePage extends StatefulWidget {
  const _KeyUnreadablePage();

  @override
  State<_KeyUnreadablePage> createState() => _KeyUnreadablePageState();
}

class _KeyUnreadablePageState extends State<_KeyUnreadablePage> {
  /// Whether the user has a backup that opens the account.
  bool _hasBackup = false;

  Future<void> _check(Widget page) async {
    final isGood = await openPage<bool>(context, page);
    if (isGood == true && mounted) setState(() => _hasBackup = true);
  }

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    final keyTexts = KeysLocalizations.of(context);
    final security = CoreScope.of(context).security();
    return StepPage(
      heading: alertTitle(context, SecurityAlert.keyUnreadable),
      intro: alertText(context, SecurityAlert.keyUnreadable),
      actions: [
        if (_hasBackup)
          UsirButton(
            key: const Key('alert.logOut'),
            label: texts.securityLogOut,
            onPressed: () => openPage<void>(context, const LogOutPage()),
          ),
      ],
      children: [
        if (_hasBackup)
          NoticeCard(
            tone: Tone.success,
            text: texts.securityAlertUnreadableGood,
          ),
        Section(
          children: [
            SectionRow(
              key: const Key('alert.checkWords'),
              title: keyTexts.keysCheckWordsHeading,
              onTap: () => _check(const KeyWordsCheckPage(canSave: false)),
            ),
            SectionRow(
              key: const Key('alert.checkFile'),
              title: keyTexts.keysFileCheckHeading,
              onTap: () => _check(
                KeyFileCheckPage(
                  job: accountKeyFile(security),
                  isNew: false,
                  canSave: false,
                ),
              ),
            ),
          ],
        ),
        NoticeCard(
          tone: Tone.warning,
          title: texts.securityAlertUnreadableNone,
          text: texts.securityAlertUnreadableNoneText,
          actions: const [_ExportButton(rank: ButtonRank.plain)],
        ),
      ],
    );
  }
}

/// This phone does not know how the key of the account was replaced, which a
/// file from after that says.
class _KeyHistoryPage extends StatelessWidget {
  const _KeyHistoryPage();

  Future<void> _open(BuildContext context) async {
    final isImported = await openPage<bool>(context, const OpenBackupPage());
    if (isImported == true && context.mounted) closePageOf<void>(context);
  }

  @override
  Widget build(BuildContext context) => StepPage(
    heading: alertTitle(context, SecurityAlert.keyHistoryMissing),
    intro: alertText(context, SecurityAlert.keyHistoryMissing),
    actions: [
      UsirButton(
        key: const Key('alert.openFile'),
        label: BackupLocalizations.of(context).backupPickFile,
        onPressed: () => _open(context),
      ),
    ],
  );
}

/// Leads to a backup file with what this phone still has.
class _ExportButton extends StatelessWidget {
  const _ExportButton({required this.rank});

  final ButtonRank rank;

  @override
  Widget build(BuildContext context) => UsirButton(
    key: const Key('alert.export'),
    label: BackupLocalizations.of(context).backupExport,
    rank: rank,
    expand: rank != ButtonRank.plain,
    onPressed: () => openPage<void>(context, const ExportBackupPage()),
  );
}

/// [alert], which is over, and goes away once the user has read it.
class _ReadOncePage extends StatefulWidget {
  const _ReadOncePage({required this.alert});

  final SecurityAlert alert;

  @override
  State<_ReadOncePage> createState() => _ReadOncePageState();
}

class _ReadOncePageState extends State<_ReadOncePage> {
  final _dismiss = UserAction();

  @override
  void dispose() {
    _dismiss.dispose();
    super.dispose();
  }

  Future<void> _onRead() async {
    final security = CoreScope.of(context).security();
    final isGone = await _dismiss.run(
      () => security.dismissAlert(alert: widget.alert),
    );
    if (isGone && mounted) closePageOf<void>(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _dismiss,
    builder: (context, _) => StepPage(
      heading: alertTitle(context, widget.alert),
      intro: alertText(context, widget.alert),
      actions: [
        UsirButton(
          key: const Key('alert.read'),
          label: MaterialLocalizations.of(context).okButtonLabel,
          busy: _dismiss.running,
          onPressed: _onRead,
        ),
        if (widget.alert == SecurityAlert.earlierMessagesLost)
          const _ExportButton(rank: ButtonRank.secondary),
      ],
      children: [ActionError(action: _dismiss)],
    ),
  );
}
