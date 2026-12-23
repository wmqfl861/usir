// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/task.dart';

/// The puzzle that a server asks for before it sends a code or takes a new
/// account. The core library solves it while the user still types, so that
/// they wait less afterwards; this follows it, for a page to show when it
/// has to be waited for.
class HumanCheck extends ChangeNotifier {
  HumanCheck(
    UsirApp core, {
    required String server,
    required LoginMethod method,
  }) {
    unawaited(_follow(core, server, method));
  }

  StreamSubscription<TaskProgress>? _progress;
  double? _done;
  bool _disposed = false;

  /// How much is done, from 0 to 1; null while it is not running.
  double? get done => _done;

  Future<void> _follow(UsirApp core, String server, LoginMethod method) async {
    try {
      final task = await core.auth().prepareHumanCheck(
        server: server,
        method: method,
      );
      if (_disposed) return;
      _update(0);
      _progress = task.progress().listen((progress) {
        final total = progress.total?.toDouble() ?? 0;
        // The total is what it takes on average: it can take longer.
        if (total > 0) {
          _update((progress.done.toDouble() / total).clamp(0, 0.95));
        }
      });
      await task.wait();
    } on UsirError {
      // The function that needs the solution asks for it again and says what
      // is wrong.
    }
    _update(null);
  }

  void _update(double? done) {
    if (_disposed || done == _done) return;
    _done = done;
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _progress?.cancel();
    super.dispose();
  }
}
