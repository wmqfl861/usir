// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/error.dart';
import '../core_api/generated/api/task.dart';
import '../features/common/common.dart';

/// Something the user starts with a tap and the core library carries out.
///
/// It runs once at a time, so that a second tap does nothing while the
/// first one still works, and it keeps the error of the last run for the
/// page to show. A page has one for every action, creates it in its state
/// and disposes of it there:
///
/// ```dart
/// final _send = UserAction();
///
/// Future<void> _onSend() async {
///   final sent = await _send.run(() => core.auth().startCode(...));
///   if (sent && mounted) openPage(context, CodePage(...));
/// }
///
/// ListenableBuilder(
///   listenable: _send,
///   builder: (context, _) => Column(children: [
///     if (_send.error case final error?) ErrorNotice(error: error),
///     UsirButton(label: ..., busy: _send.running, onPressed: _onSend),
///   ]),
/// )
/// ```
class UserAction extends ChangeNotifier {
  bool _running = false;
  UsirError? _error;
  bool _disposed = false;

  /// Whether it is running.
  bool get running => _running;

  /// Why the last run failed; null while it runs, after it went through and
  /// after the user cancelled it.
  UsirError? get error => _error;

  /// Runs [action] unless it is running already. True when it went through;
  /// false when it failed, was cancelled or was running.
  Future<bool> run(Future<void> Function() action) async {
    if (_running) return false;
    _update(running: true, error: null);
    try {
      await action();
      _update(running: false, error: null);
      return true;
    } on UsirError catch (error) {
      final cancelled = error.kind == ErrorKind.cancelled;
      _update(running: false, error: cancelled ? null : error);
      return false;
    } catch (error, stack) {
      // A bug in the app: report it like any uncaught error, and do not
      // leave the page waiting.
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: error,
          stack: stack,
          library: 'usir_app',
          context: ErrorDescription('while running an action of the user'),
        ),
      );
      _update(running: false, error: unexpected);
      return false;
    }
  }

  /// Forgets the error, for example when the user changes the input that it
  /// was about.
  void clear() {
    if (_error != null) _update(running: _running, error: null);
  }

  void _update({required bool running, required UsirError? error}) {
    _running = running;
    _error = error;
    _notify();
  }

  void _notify() {
    // The page may be gone by the time the core library answers.
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  /// What [error] is after the app's own code failed.
  static const unexpected = UsirError(
    kind: ErrorKind.internal,
    code: 'USIR_APP_UNEXPECTED',
    message: 'uncaught error in the app',
  );
}

/// A [UserAction] that takes a while: the core library gives a task object
/// for it, which says how far it is and can be stopped.
///
/// ```dart
/// final _export = UserTask();
///
/// final went = await _export.run(() async {
///   final task = await core.backup().exportBackup(...);
///   report = await _export.follow(
///     task.wait(),
///     progress: task.progress(),
///     stop: task.cancel,
///   );
/// });
/// ```
class UserTask extends UserAction {
  TaskProgress? _progress;
  Future<void> Function()? _stop;
  bool _isUnderWay = false;

  /// Whether the task is there. Until then the core library looks at what the
  /// user has given it, which it may refuse.
  bool get isUnderWay => _isUnderWay;

  /// How far it is; null while nothing runs, and until the core library has
  /// said so.
  TaskProgress? get progress => _progress;

  /// How much of it is done, from 0 to 1; null while nobody knows.
  double? get part => _progress?.part;

  /// Whether [stop] can end it now.
  bool get canStop => _stop != null;

  /// Waits for the [outcome] of the task that [run] has started, and tells
  /// the page of its [progress] meanwhile. [stop] asks the task to end.
  Future<T> follow<T>(
    Future<T> outcome, {
    required Stream<TaskProgress> progress,
    required Future<void> Function() stop,
  }) async {
    _stop = stop;
    _isUnderWay = true;
    _notify();
    final updates = progress.listen((progress) {
      _progress = progress;
      _notify();
    });
    try {
      return await outcome;
    } finally {
      _progress = null;
      _stop = null;
      _isUnderWay = false;
      unawaited(updates.cancel());
    }
  }

  /// Asks the task to end, which then counts as cancelled. What it has done
  /// stays.
  Future<void> stop() async {
    final stop = _stop;
    // It is on its way out, and asking again changes nothing.
    _stop = null;
    _notify();
    await stop?.call();
  }
}

/// The error of [action], for as long as it has one.
class ActionError extends StatelessWidget {
  const ActionError({super.key, required this.action, this.describe});

  /// The action.
  final UserAction action;

  /// What to tell the user, when the page knows better than [errorText].
  final String Function(BuildContext context, UsirError error)? describe;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: action,
    builder: (context, _) => switch (action.error) {
      null => const SizedBox.shrink(),
      final error => ErrorNotice(
        error: error,
        text: describe?.call(context, error),
      ),
    },
  );
}

/// How far something is, as a line on the page shows it.
extension TaskProgressPart on TaskProgress {
  /// How much of it is done, from 0 to 1; null while nobody knows.
  double? get part => switch (total) {
    final total? when total > BigInt.zero => done / total,
    _ => null,
  };
}
