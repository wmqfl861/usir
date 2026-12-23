// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/list_changes.dart';
import '../conversation/conversation_host.dart';

/// The group files of a community, the latest first, and how much space they
/// take, both kept up to date. The community has to stay open meanwhile.
class GroupFileList extends ChangeNotifier implements ShownMessages {
  GroupFileList(this._community) {
    _states = _community.groupFilesState().listen((state) {
      _state = state;
      notifyListeners();
    });
    fetchAgain();
  }

  final Community _community;
  late final StreamSubscription<GroupFilesState> _states;
  StreamSubscription<List<GroupFileListDiff>>? _changes;
  final List<MessageView> _files = [];
  GroupFilesState? _state;
  bool _loaded = false;

  /// The messages that brought the files; `null` before they are here.
  List<MessageView>? get files => _loaded ? List.unmodifiable(_files) : null;

  /// Whether the list goes back to the first file; `null` while nobody knows.
  OlderFiles? get older => _state?.older;

  /// The space for files on the server of the user's account; `null` until
  /// that server has said.
  FileSpace? get space => _state?.space;

  /// Listens to the list anew, which makes the core library fetch the older
  /// files again that did not come. Those that are here stay.
  void fetchAgain() {
    unawaited(_changes?.cancel());
    _changes = _community.groupFiles().listen((batch) {
      for (final change in batch) {
        applyGroupFileChange(_files, change);
      }
      _loaded = true;
      notifyListeners();
    });
  }

  @override
  MessageView? message(String messageId) {
    for (final file in _files) {
      if (file.messageId == messageId) return file;
    }
    return null;
  }

  @override
  void dispose() {
    unawaited(_states.cancel());
    unawaited(_changes?.cancel());
    super.dispose();
  }
}
