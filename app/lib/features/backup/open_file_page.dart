// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/backup.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'backup_texts.dart';
import 'l10n/backup_localizations.dart';
import 'opened_backup.dart';
import 'picked_file.dart';

/// Has the user choose a backup file or a key file and opens it with its
/// password. Whose it is comes on the next page.
class OpenFilePage extends StatefulWidget {
  const OpenFilePage({
    super.key,
    required this.heading,
    required this.intro,
    required this.next,
  });

  /// What the user is about to do.
  final String heading;

  /// Which file, and what for.
  final String intro;

  /// The page about the file that is open, which stays so until this page
  /// closes, or longer if somebody holds it. When that one closes with true,
  /// the user is through with the file, and this page closes, too.
  final Widget Function(OpenedBackup backup) next;

  @override
  State<OpenFilePage> createState() => _OpenFilePageState();
}

class _OpenFilePageState extends State<OpenFilePage> {
  final _open = UserAction();
  final _password = TextEditingController();
  PickedFile? _file;
  OpenedBackup? _opened;

  /// Whether the page about the file is on top of this one. It has no secret
  /// on it, so that nothing keeps the user from a screenshot there.
  bool _isCovered = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _file ??= PickedFile(SystemScope.of(context));
  }

  @override
  void dispose() {
    _open.dispose();
    _password.dispose();
    _file?.dispose();
    _opened?.release();
    super.dispose();
  }

  Future<void> _go(FileCopy copy) async {
    final backup = CoreScope.of(context).backup();
    BackupFile? file;
    await _open.run(
      () async => file = await backup.openBackup(
        path: copy.path,
        password: _password.text,
      ),
    );
    final opened = file;
    if (opened == null) return;
    if (!mounted) return opened.dispose();
    _opened?.release();
    final next = _opened = OpenedBackup(opened, copy);
    // It has done what it was for.
    _password.clear();
    setState(() => _isCovered = true);
    final isDone = await openPage<bool>(context, widget.next(next));
    if (!mounted) return;
    if (isDone == true) return closePageOf(context, true);
    setState(() => _isCovered = false);
  }

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    final file = _file!;
    final page = ListenableBuilder(
      listenable: Listenable.merge([_open, _password, file]),
      builder: (context, _) {
        final copy = file.copy;
        return StepPage(
          heading: widget.heading,
          intro: widget.intro,
          actions: [
            UsirButton(
              key: const Key('file.open'),
              label: texts.backupOpenGo,
              busy: _open.running,
              onPressed: copy == null || _password.text.isEmpty
                  ? null
                  : () => _go(copy),
            ),
          ],
          children: [
            FileField(
              key: const Key('file.pick'),
              file: file,
              enabled: !_open.running,
              onChanged: _open.clear,
            ),
            SecretField(
              key: const Key('file.password'),
              controller: _password,
              label: texts.backupPassword,
              enabled: !_open.running,
              onChanged: (_) => _open.clear(),
            ),
            ActionError(action: _open, describe: backupErrorText),
          ],
        );
      },
    );
    return _isCovered ? page : SecretScreen(child: page);
  }
}
