// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../backup/backup_first.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import 'l10n/security_localizations.dart';

/// Deletes from this phone what is left of an account that is not logged in
/// any more. The app begins anew then.
class RemoveAccountPage extends StatefulWidget {
  const RemoveAccountPage({super.key});

  @override
  State<RemoveAccountPage> createState() => _RemoveAccountPageState();
}

class _RemoveAccountPageState extends State<RemoveAccountPage> {
  final _remove = UserAction();

  @override
  void dispose() {
    _remove.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    return ListenableBuilder(
      listenable: _remove,
      builder: (context, _) => StepPage(
        heading: texts.securityRemoveAccount,
        intro: texts.securityRemoveAccountText,
        actions: [
          UsirButton(
            key: const Key('remove.go'),
            label: texts.securityMessagesDelete,
            danger: true,
            busy: _remove.running,
            onPressed: () =>
                _remove.run(() => auth.logOut(keepMessages: false)),
          ),
        ],
        children: [
          BackupFirst(text: BackupLocalizations.of(context).backupFirstDelete),
          ActionError(action: _remove),
        ],
      ),
    );
  }
}
