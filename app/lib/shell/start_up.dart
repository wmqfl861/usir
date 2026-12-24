// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/error.dart';
import '../design/design.dart';
import '../features/common/common.dart';
import '../platform/push.dart';
import '../platform/updates.dart';
import 'system_services.dart';
import 'user_action.dart';
import 'usir_shell.dart';

/// Opens the core library, then shows the app on it. When that fails, for
/// example because the message history cannot be opened, it says why and lets
/// the user try again: an app that starts without the history would look as
/// if there were no messages.
class StartUp extends StatefulWidget {
  const StartUp({
    super.key,
    required this.open,
    this.system = const NoSystemServices(),
    this.push,
    this.updates,
    this.home,
  });

  /// Opens the core library.
  final Future<UsirApp> Function() open;

  /// What the phone does for the pages.
  final SystemServices system;

  /// Has the user hear of new messages while the app is closed, from the
  /// moment that the core library is open; gives null on a phone where the
  /// app cannot do that yet. Without it nobody does.
  final PhonePush? Function(UsirApp core)? push;

  /// Has the app look for newer versions of itself, likewise; null in one
  /// that a store updates.
  final Future<AppUpdates> Function(UsirApp core)? updates;

  /// The first page, for the measuring app; by default the one of [UsirShell].
  final Widget? home;

  @override
  State<StartUp> createState() => _StartUpState();
}

class _StartUpState extends State<StartUp> {
  final _opening = UserAction();
  UsirApp? _core;
  PhonePush? _push;
  AppUpdates? _updates;

  @override
  void initState() {
    super.initState();
    useWholeScreen();
    _open();
  }

  Future<void> _open() => _opening.run(() async {
    final core = await widget.open();
    _push = widget.push?.call(core);
    _core = core;
    unawaited(_startUpdates(core));
  });

  /// The app does not wait for this. Without it, it only does not speak of
  /// updates.
  Future<void> _startUpdates(UsirApp core) async {
    final updates = await widget.updates?.call(core);
    if (mounted) setState(() => _updates = updates);
  }

  @override
  void dispose() {
    _opening.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _opening,
    builder: (context, _) => switch ((_core, _opening.error)) {
      (final core?, _) => switch (widget.home) {
        null => UsirShell(
          core: core,
          system: widget.system,
          push: _push,
          updates: _updates,
        ),
        final home => UsirShell(
          core: core,
          system: widget.system,
          push: _push,
          updates: _updates,
          home: home,
        ),
      },
      (null, final error?) => UsirFrame(
        home: StartUpErrorPage(error: error, onRetry: _open),
      ),
      (null, null) => const UsirFrame(home: Scaffold(body: PageLoading())),
    },
  );
}

/// Why the app does not start.
class StartUpErrorPage extends StatelessWidget {
  const StartUpErrorPage({
    super.key,
    required this.error,
    required this.onRetry,
  });

  /// What went wrong.
  final UsirError error;

  /// Tries again.
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) => UsirPage.custom(
    title: CommonLocalizations.of(context).commonAppName,
    body: PageError(error: error, onRetry: onRetry),
  );
}
