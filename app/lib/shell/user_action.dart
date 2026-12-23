// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/error.dart';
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
