// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../keys/key_texts.dart';
import '../keys/l10n/keys_localizations.dart';
import 'l10n/account_localizations.dart';
import 'repair_page.dart';

/// Instead of the app when the message history on this phone cannot be
/// opened: why, and what is left to do. An app that went on without it would
/// look as if there were no messages.
class ArchiveUnavailablePage extends StatefulWidget {
  const ArchiveUnavailablePage({super.key, required this.reason});

  /// Why it cannot be opened.
  final SessionReason? reason;

  @override
  State<ArchiveUnavailablePage> createState() => _ArchiveUnavailablePageState();
}

class _ArchiveUnavailablePageState extends State<ArchiveUnavailablePage> {
  final _logIn = UserAction();
  final _startOver = UserAction();
  AuthApi? _auth;

  /// Whether the key of a key identity is still on this phone. It is not in
  /// the history, and may be all the user has of the account.
  bool _hasKey = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_auth == null) _lookForKey(_auth = CoreScope.of(context).auth());
  }

  Future<void> _lookForKey(AuthApi auth) async {
    try {
      final identity = await auth.loginIdentity();
      if (mounted) setState(() => _hasKey = identity is LoginIdentity_Key);
    } on UsirError {
      // Then the page offers what is always there.
    }
  }

  @override
  void dispose() {
    _logIn.dispose();
    _startOver.dispose();
    super.dispose();
  }

  Future<void> _onStartOver() async {
    final texts = AccountLocalizations.of(context);
    final lost = _hasKey
        ? KeysLocalizations.of(context).keysArchiveStartOver
        : texts.accountArchiveStartOverKey;
    final sure = await confirm(
      context,
      title: texts.accountArchiveStartOverTitle,
      text: '${texts.accountArchiveStartOverHint}\n\n$lost',
      confirmLabel: texts.accountArchiveStartOver,
      danger: true,
    );
    if (sure) await _startOver.run(() => _auth!.logOut(keepMessages: false));
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.auth().archiveState(),
    builder: (context, archive) => archive == null
        ? const Scaffold(body: PageLoading())
        : _page(context, canRepair: archive.damaged),
  );

  Widget _page(BuildContext context, {required bool canRepair}) {
    final texts = AccountLocalizations.of(context);
    final keyTexts = KeysLocalizations.of(context);
    final reason = widget.reason;
    // Only a newer app can open the history of a newer app, and deleting it
    // would lose what an update brings back.
    final canStartOver = reason != SessionReason.archiveTooNew;
    final canLogIn = canStartOver && _hasKey;
    return ListenableBuilder(
      listenable: Listenable.merge([_logIn, _startOver]),
      builder: (context, _) {
        final busy = _logIn.running || _startOver.running;
        return StepPage(
          heading: texts.accountArchiveHeading,
          intro: switch (reason) {
            SessionReason.archiveKeyMissing => texts.accountArchiveKeyMissing,
            SessionReason.archiveTooNew => texts.accountArchiveTooNew,
            _ when canRepair => texts.accountArchiveRepairable,
            _ => texts.accountArchiveDamaged,
          },
          actions: [
            if (canRepair)
              UsirButton(
                key: const Key('archive.repair'),
                label: texts.accountRepair,
                onPressed: busy ? null : () => openRepair(context),
              ),
            if (canLogIn)
              UsirButton(
                key: const Key('archive.logIn'),
                label: keyTexts.keysHereLogIn,
                rank: canRepair ? ButtonRank.secondary : ButtonRank.primary,
                busy: _logIn.running,
                onPressed: busy
                    ? null
                    : () => _logIn.run(_auth!.logInAgainWithKey),
              ),
            if (canStartOver)
              UsirButton(
                key: const Key('archive.startOver'),
                label: texts.accountArchiveStartOver,
                rank: canLogIn || canRepair
                    ? ButtonRank.plain
                    : ButtonRank.primary,
                danger: true,
                busy: _startOver.running,
                onPressed: busy ? null : _onStartOver,
              ),
          ],
          children: [
            if (canLogIn)
              NoticeCard(
                title: keyTexts.keysHereTitle,
                text: canRepair
                    ? texts.accountArchiveRepairFirst
                    : keyTexts.keysArchiveText,
              )
            else if (canStartOver)
              NoticeCard(text: texts.accountArchiveStartOverHint),
            ActionError(action: _logIn, describe: storedKeyErrorText),
            ActionError(action: _startOver),
          ],
        );
      },
    );
  }
}
