// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'backup_texts.dart';
import 'l10n/backup_localizations.dart';
import 'opened_backup.dart';

/// A file that the user has chosen in the system's dialog, as a copy that
/// the core library can open. A page creates one in its state, shows it with
/// a [FileField] and disposes of it there, which deletes the copy unless
/// somebody still holds that.
class PickedFile extends ChangeNotifier {
  PickedFile(this._system, {this.limit});

  final SystemServices _system;

  /// The most bytes that a file of the right kind can have, if that is
  /// known: a larger one is not copied.
  final int? limit;

  FileCopy? _copy;
  String _name = '';
  bool _disposed = false;

  /// The copy; `null` before the user has chosen a file.
  FileCopy? get copy => _copy;

  /// Where the copy is.
  String? get path => _copy?.path;

  /// What the file was called where the user has it.
  String get name => _name;

  /// Lets the user choose. The file from before stays when they close the
  /// dialog, or the new one cannot be read.
  Future<void> pick() async {
    final path = await _system.newFile();
    String? name;
    try {
      name = await _system.pickFile(to: path, limit: limit);
    } finally {
      if (name == null || _disposed) await _system.deleteFile(path);
    }
    if (name == null || _disposed) return;
    final before = _copy;
    _copy = FileCopy(_system, path: path);
    _name = name;
    notifyListeners();
    await before?.release();
  }

  @override
  void dispose() {
    _disposed = true;
    _copy?.release();
    super.dispose();
  }
}

/// The file that the user has chosen, or a way to choose one.
class FileField extends StatefulWidget {
  const FileField({
    super.key,
    required this.file,
    this.enabled = true,
    this.onChanged,
  });

  /// The file.
  final PickedFile file;

  /// Whether another one can be chosen now.
  final bool enabled;

  /// Called when the user has chosen another file.
  final VoidCallback? onChanged;

  @override
  State<FileField> createState() => _FileFieldState();
}

class _FileFieldState extends State<FileField> {
  final _pick = UserAction();

  @override
  void dispose() {
    _pick.dispose();
    super.dispose();
  }

  Future<void> _onPick() async {
    final before = widget.file.path;
    await _pick.run(widget.file.pick);
    if (mounted && widget.file.path != before) widget.onChanged?.call();
  }

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    final colors = UsirColors.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_pick, widget.file]),
      builder: (context, _) {
        final picked = widget.file.path != null;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Gaps.m,
          children: [
            Section(
              children: [
                SectionRow(
                  leading: Icon(
                    picked ? Icons.check_circle : Icons.folder_open_outlined,
                    color: picked ? colors.success : colors.accent,
                  ),
                  title: picked ? widget.file.name : texts.backupPickFile,
                  subtitle: picked ? texts.backupPickAnother : null,
                  opens: false,
                  trailing: _pick.running
                      ? const SizedBox.square(
                          dimension: 20,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : null,
                  onTap: widget.enabled && !_pick.running ? _onPick : null,
                ),
              ],
            ),
            if (_pick.error case final error?)
              ErrorNotice(error: error, text: backupErrorText(context, error)),
          ],
        );
      },
    );
  }
}
