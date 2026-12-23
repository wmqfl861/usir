// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/auth.dart';
import '../features/account/archive_unavailable_page.dart';
import '../features/account/new_account_page.dart';
import '../features/account/takeover_page.dart';
import '../features/account/welcome_page.dart';
import '../features/common/common.dart';
import '../features/recovery/recovery_page.dart';
import 'core_scope.dart';
import 'home_tabs.dart';
import 'navigation.dart';

/// The first page of the app, by where the account on this phone stands:
/// the way in without an account, the three tabs with one, and what comes
/// between them.
///
/// It follows the session of the core library, whatever page started the
/// change. When another first page comes up, the pages above the old one
/// close: they were about something that is over. So do those on which the
/// user logged in again.
class SessionGate extends StatefulWidget {
  const SessionGate({super.key});

  @override
  State<SessionGate> createState() => _SessionGateState();
}

/// The first pages.
enum _Stage { welcome, takeover, home, archiveUnavailable }

class _SessionGateState extends State<SessionGate> {
  UsirApp? _core;
  StreamSubscription<SessionState>? _subscription;
  SessionState? _session;

  /// Whether the user has just signed up and is not through with what comes
  /// after that.
  bool _isNewAccount = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (identical(core, _core)) return;
    _core = core;
    _subscription?.cancel();
    _session = null;
    _subscription = core.sessionState().listen(_take);
  }

  @override
  void dispose() {
    _subscription?.cancel();
    super.dispose();
  }

  static _Stage _stageOf(SessionState session) => switch (session.phase) {
    SessionPhase.signedOut => _Stage.welcome,
    SessionPhase.takeoverPending => _Stage.takeover,
    SessionPhase.signedIn || SessionPhase.readOnly => _Stage.home,
    SessionPhase.archiveUnavailable => _Stage.archiveUnavailable,
  };

  static bool _closesPages(SessionState before, SessionState session) =>
      _stageOf(before) != _stageOf(session) ||
      (before.phase == SessionPhase.readOnly &&
          session.phase == SessionPhase.signedIn);

  void _take(SessionState session) {
    final before = _session;
    final closesPages = before != null && _closesPages(before, session);
    setState(() {
      _session = session;
      if (_stageOf(session) == _Stage.welcome) _isNewAccount = false;
    });
    if (closesPages) backToTabs(context);
  }

  void _onLoggedIn(LoginOutcome outcome) {
    if (!mounted || outcome != LoginOutcome.newAccount) return;
    setState(() => _isNewAccount = true);
  }

  /// The user is through with what comes after signing up.
  void _openTabs() {
    setState(() => _isNewAccount = false);
    backToTabs(context);
  }

  @override
  Widget build(BuildContext context) {
    final session = _session;
    if (session == null) return const Scaffold(body: PageLoading());
    return switch (_stageOf(session)) {
      _Stage.welcome => WelcomePage(
        reason: session.reason,
        onLoggedIn: _onLoggedIn,
      ),
      _Stage.takeover => const TakeoverPage(),
      _Stage.home when _isNewAccount => NewAccountPage(
        onNext: () => openPage<void>(context, RecoveryPage(onDone: _openTabs)),
      ),
      _Stage.home => const HomeTabs(),
      _Stage.archiveUnavailable => ArchiveUnavailablePage(
        reason: session.reason,
      ),
    };
  }
}
