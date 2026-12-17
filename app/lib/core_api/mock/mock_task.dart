// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import '../generated/api/error.dart';
import '../generated/api/task.dart';
import 'mock_support.dart';

/// The mock of [TaskHandle]: a task that the test drives with [report]
/// and [finish]. A cancel ends it at once with `ErrorKind.cancelled`.
class MockTaskHandle with MockOpaque implements TaskHandle {
  MockTaskHandle() {
    // An outcome that nobody waits for is not an unhandled error.
    _outcome.future.ignore();
  }

  final _updates = StreamController<TaskProgress>.broadcast(sync: true);
  final _outcome = Completer<void>();
  TaskProgress? _latest;

  /// Whether the app asked the task to stop.
  bool cancelRequested = false;

  /// Whether the task has ended.
  bool get ended => _outcome.isCompleted;

  /// Sends a progress update to the listeners.
  void report(TaskProgress progress) {
    if (ended) return;
    _latest = progress;
    _updates.add(progress);
  }

  /// Ends the task: successfully, or with [error].
  void finish([UsirError? error]) {
    if (ended) return;
    if (error == null) {
      _outcome.complete();
    } else {
      _outcome.completeError(error);
    }
    _updates.close();
  }

  @override
  Stream<TaskProgress> progress() => Stream<TaskProgress>.multi((listener) {
    final latest = _latest;
    if (latest != null) listener.add(latest);
    if (ended) {
      listener.close();
      return;
    }
    final updates = _updates.stream.listen(
      listener.add,
      onDone: listener.close,
    );
    listener.onCancel = updates.cancel;
  });

  @override
  Future<void> cancel() async {
    cancelRequested = true;
    finish(MockErrors.cancelled);
  }

  @override
  Future<void> wait() => _outcome.future;
}
