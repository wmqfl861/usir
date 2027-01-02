// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/widgets.dart';

import '../core_api/generated/api/app.dart';
import 'core_scope.dart';

/// Follows the connection to the account's server for all pages, and tells
/// them of a gap once it has lasted a moment: most are over before anybody
/// could read about them, and what a page says about one moves the rest of
/// it.
class ConnectionWatch extends StatefulWidget {
  const ConnectionWatch({super.key, required this.child});

  /// The pages.
  final Widget child;

  /// How long a gap lasts before the pages hear of it.
  static const patience = Duration(seconds: 3);

  /// What keeps the messages from going through right now; null while they
  /// do, or nobody waits for them.
  static Connection? gapOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Gap>()?.gap;

  @override
  State<ConnectionWatch> createState() => _ConnectionWatchState();
}

class _ConnectionWatchState extends State<ConnectionWatch> {
  UsirApp? _core;
  StreamSubscription<Connection>? _subscription;

  /// What the core library said last, if that is a gap.
  Connection? _gap;

  /// Whether the gap has lasted long enough, which [_wait] waits for.
  bool _lasts = false;
  Timer? _wait;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (identical(core, _core)) return;
    _core = core;
    _subscription?.cancel();
    _end();
    _subscription = core.connection().listen(_take);
  }

  @override
  void dispose() {
    _subscription?.cancel();
    _wait?.cancel();
    super.dispose();
  }

  void _end() {
    _gap = null;
    _lasts = false;
    _wait?.cancel();
    _wait = null;
  }

  void _take(Connection connection) {
    final isGap = switch (connection) {
      Connection.idle || Connection.connected => false,
      Connection.connecting ||
      Connection.noNetwork ||
      Connection.serverUnreachable ||
      Connection.wrongDate ||
      Connection.storageFull => true,
    };
    if (!isGap) return setState(_end);
    setState(() => _gap = connection);
    // One gap can have several reasons, one after the other.
    _wait ??= Timer(
      ConnectionWatch.patience,
      () => setState(() => _lasts = true),
    );
  }

  @override
  Widget build(BuildContext context) =>
      _Gap(gap: _lasts ? _gap : null, child: widget.child);
}

class _Gap extends InheritedWidget {
  const _Gap({required this.gap, required super.child});

  final Connection? gap;

  @override
  bool updateShouldNotify(_Gap oldWidget) => gap != oldWidget.gap;
}
