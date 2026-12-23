// SPDX-License-Identifier: AGPL-3.0-only

import '../../core_api/generated/api/backup.dart';
import '../../shell/system_services.dart';

/// The copy of a file that the user has chosen, where the core library can
/// open it. It is deleted once nobody holds it any more: whoever makes one
/// holds it, and everybody else who needs it says so with [hold].
class FileCopy {
  FileCopy(this._system, {required this.path});

  final SystemServices _system;

  /// Where it is.
  final String path;

  int _holders = 1;

  /// Keeps the copy until [release].
  void hold() {
    assert(_holders > 0, 'the copy is deleted already');
    _holders++;
  }

  /// Is done with it.
  Future<void> release() async {
    assert(_holders > 0, 'released more often than held');
    if (--_holders == 0) await _system.deleteFile(path);
  }
}

/// A backup file or key file that its password has opened, with the copy
/// that the core library reads. It closes once nobody holds it any more:
/// whoever makes one holds it, and everybody else who needs it says so with
/// [hold].
class OpenedBackup {
  OpenedBackup(this.file, this._copy) {
    _copy.hold();
  }

  /// The file.
  final BackupFile file;

  final FileCopy _copy;
  int _holders = 1;

  /// Keeps the file open until [release].
  void hold() {
    assert(_holders > 0, 'the file is closed already');
    _holders++;
  }

  /// Is done with it.
  void release() {
    assert(_holders > 0, 'released more often than held');
    if (--_holders > 0) return;
    file.dispose();
    _copy.release();
  }
}
