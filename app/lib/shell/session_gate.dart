// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/auth.dart';
import '../core_api/session.dart';
import '../features/account/archive_unavailable_page.dart';
import '../features/account/log_in_code_page.dart';
import '../features/account/login_draft.dart';
import '../features/account/new_account_page.dart';
import '../features/account/read_only_page.dart' show canLogInAgain;
import '../features/account/service_page.dart';
import '../features/account/welcome_page.dart';
import '../features/common/common.dart';
import '../features/moving/bring_over_page.dart';
import '../features/recovery/recovery_page.dart';
import '../generated/usir_constants.g.dart';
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
///
/// When the app was closed in the middle of a login, it starts where the user
/// was: on a phone with little memory that happens while they look for the
/// code in another app, or log in to Google or Apple in the browser.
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

  /// The server of the account that was here until now, or of the login that
  /// was under way when the app was closed. Whoever logs in again most likely
  /// does so there, and need not type its name once more.
  String? _server;

  /// What the user has just signed up or logged in to, until they are through
  /// with what comes after that.
  LoggedIn? _loggedIn;

  /// Whether the first page waits until it is known if there is another one
  /// to start with ([_goOnWithLogin]).
  bool _waits = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (identical(core, _core)) return;
    _core = core;
    _subscription?.cancel();
    _session = null;
    _waits = false;
    _subscription = core.sessionState().listen(_take);
  }

  @override
  void dispose() {
    _subscription?.cancel();
    _loggedIn?.backup?.release();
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
      (!before.isLoggedIn && session.isLoggedIn);

  /// Whether the user can log in, or log in again.
  static bool _canLogIn(SessionState session) => switch (session.phase) {
    SessionPhase.signedOut => true,
    SessionPhase.readOnly => canLogInAgain(session.reason),
    _ => false,
  };

  void _take(SessionState session) {
    final before = _session;
    final closesPages = before != null && _closesPages(before, session);
    // The user has had the choice of what comes along before a takeover ends.
    final isThrough = switch (session) {
      SessionState(phase: SessionPhase.takeoverPending) => false,
      SessionState(isLoggedIn: true) =>
        before?.phase == SessionPhase.takeoverPending,
      _ => true,
    };
    setState(() {
      _session = session;
      if (session.userId case final userId?) _server = serverOfAccount(userId);
      if (isThrough) _keep(null);
    });
    if (closesPages) backToTabs(context);
    if (before == null && _canLogIn(session)) _goOnWithLogin();
  }

  /// Opens the page of the login that was under way when the app was closed,
  /// if there is one. It comes up together with the first page, to which the
  /// way back leads.
  Future<void> _goOnWithLogin() async {
    final core = _core!;
    setState(() => _waits = true);
    LoginUnderWay? login;
    try {
      login = await core.auth().loginUnderWay();
    } finally {
      if (mounted && identical(core, _core)) {
        setState(() {
          _waits = false;
          _server = login?.server ?? _server;
        });
      }
    }
    if (!mounted || !identical(core, _core)) return;
    final session = _session;
    if (login == null || session == null || !_canLogIn(session)) return;
    final page = session.phase == SessionPhase.signedOut
        ? _pageOf(login)
        : _pageAgainOf(login);
    await openPage<void>(context, page, atOnce: true);
  }

  Widget _pageOf(LoginUnderWay login) => switch (login) {
    LoginUnderWay_Code(
      :final server,
      :final to,
      :final inviteCode,
      :final sent,
    ) =>
      LogInCodePage(
        server: server,
        to: to,
        inviteCode: inviteCode,
        sent: sent,
        onLoggedIn: _onLoggedIn,
      ),
    LoginUnderWay_Service(:final server, :final service, :final url) =>
      ServicePage.goOn(
        server: server,
        service: service,
        url: url,
        onLoggedIn: _onLoggedIn,
      ),
  };

  /// The one of the account on this phone.
  static Widget _pageAgainOf(LoginUnderWay login) => switch (login) {
    LoginUnderWay_Code(:final server, :final to, :final sent) =>
      LogInCodePage.again(server: server, to: to, sent: sent),
    LoginUnderWay_Service(:final server, :final service, :final url) =>
      ServicePage.goOnAgain(server: server, service: service, url: url),
  };

  /// Puts [loggedIn] in place of the login before.
  void _keep(LoggedIn? loggedIn) {
    loggedIn?.backup?.hold();
    _loggedIn?.backup?.release();
    _loggedIn = loggedIn;
  }

  void _onLoggedIn(LoggedIn result) {
    if (mounted) setState(() => _keep(result));
  }

  /// The user is through with what comes after signing up or logging in.
  void _openTabs() {
    setState(() => _keep(null));
    backToTabs(context);
  }

  @override
  Widget build(BuildContext context) {
    final session = _session;
    if (session == null || _waits) return const Scaffold(body: PageLoading());
    return switch (_stageOf(session)) {
      _Stage.welcome => WelcomePage(
        reason: session.reason,
        server: _server ?? UsirConstants.officialServerName,
        onLoggedIn: _onLoggedIn,
      ),
      _Stage.takeover => BringOverPage.takeover(backup: _loggedIn?.backup),
      _Stage.home => switch (_loggedIn) {
        LoggedIn(outcome: LoginOutcome.newAccount) => NewAccountPage(
          onNext: () =>
              openPage<void>(context, RecoveryPage(onDone: _openTabs)),
        ),
        LoggedIn(outcome: LoginOutcome.existingAccount, :final backup) =>
          BringOverPage.back(backup: backup, onDone: _openTabs),
        null => const HomeTabs(),
      },
      _Stage.archiveUnavailable => ArchiveUnavailablePage(
        reason: session.reason,
      ),
    };
  }
}
