// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../../shell/website.dart';
import '../backup/backup_page.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import '../keys/key_log_in_page.dart';
import '../keys/key_texts.dart';
import '../reports/report_texts.dart';
import '../security/l10n/security_localizations.dart';
import '../security/remove_account_page.dart';
import 'human_check.dart';
import 'l10n/account_localizations.dart';
import 'log_in_code_page.dart';
import 'login_draft.dart';
import 'login_texts.dart';
import 'operator_contact.dart';
import 'service_page.dart';

/// Whether logging in again helps where the account can only be read for
/// [reason].
bool canLogInAgain(SessionReason? reason) => switch (reason) {
  SessionReason.accountDeleted ||
  SessionReason.accountGone ||
  SessionReason.accountSuspended => false,
  _ => true,
};

/// Why the account on this phone can only be read now, and what helps:
/// logging in again the way the user always did, an appeal, or making room
/// for another account.
class ReadOnlyPage extends StatefulWidget {
  const ReadOnlyPage({super.key});

  @override
  State<ReadOnlyPage> createState() => _ReadOnlyPageState();
}

class _ReadOnlyPageState extends State<ReadOnlyPage> {
  final _load = UserAction();
  final _logIn = UserAction();
  UsirApp? _core;
  StreamSubscription<SessionState>? _subscription;
  SessionState? _session;
  LoginIdentity? _login;

  /// Whether the phone does not know how the account logs in: a repair of its
  /// messages has lost that, and there was no login any more to ask.
  bool _isForgotten = false;
  HumanCheck? _humanCheck;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (identical(core, _core)) return;
    _core = core;
    _subscription?.cancel();
    _subscription = core.sessionState().listen(_take);
    _loadLogin();
  }

  @override
  void dispose() {
    _subscription?.cancel();
    _load.dispose();
    _logIn.dispose();
    _humanCheck?.dispose();
    super.dispose();
  }

  void _take(SessionState session) {
    if (session.phase == SessionPhase.readOnly) {
      setState(() => _session = session);
    } else if (_session?.isSuspended ?? false) {
      // Nothing but this page is over: the phone was logged in all the time.
      toast(context, AccountLocalizations.of(context).accountSuspensionOver);
      closePageOf<void>(context);
    }
    // Once the user has logged in again, the app closes this page.
  }

  Future<void> _loadLogin() => _load.run(() async {
    final login = await _core!.auth().loginIdentity();
    if (!mounted) return;
    setState(() {
      _login = login;
      _isForgotten = login == null;
    });
  });

  Future<void> _go(String server, LoginIdentity login) {
    final auth = _core!.auth();
    return switch (login) {
      LoginIdentity_Email(:final address) => _sendCode(
        server,
        LoginMethod.email,
        CodeAddress.email(address: address),
      ),
      LoginIdentity_Phone(:final number) => _sendCode(
        server,
        LoginMethod.phone,
        CodeAddress.phone(number: number),
      ),
      LoginIdentity_Google() => _open(
        server,
        (draft) => ServicePage(draft: draft, service: LoginService.google),
      ),
      LoginIdentity_Apple() => _open(
        server,
        (draft) => ServicePage(draft: draft, service: LoginService.apple),
      ),
      LoginIdentity_Key() when _hasKey => _logIn.run(auth.logInAgainWithKey),
      LoginIdentity_Key() => _open(
        server,
        (draft) => KeyLogInPage(draft: draft),
      ),
    };
  }

  Future<void> _sendCode(
    String server,
    LoginMethod method,
    CodeAddress to,
  ) async {
    final auth = _core!.auth();
    if (_humanCheck == null) {
      setState(
        () => _humanCheck = HumanCheck(_core!, server: server, method: method),
      );
    }
    late CodeSent sent;
    final went = await _logIn.run(
      () async => sent = await auth.sendLoginCode(server: server, to: to),
    );
    if (!went || !mounted) return;
    await openPage<void>(
      context,
      LogInCodePage.again(server: server, to: to, sent: sent),
    );
  }

  /// Opens [page] once the server has said what it is like.
  Future<void> _open(
    String server,
    Widget Function(LoginDraft draft) page,
  ) async {
    final auth = _core!.auth();
    late ServerInfo info;
    final answered = await _logIn.run(
      () async => info = await auth.serverInfo(server: server),
    );
    if (!answered || !mounted) return;
    await openPage<void>(context, page(LoginDraft.again(server: info)));
  }

  /// The key on this phone is no good, so the user logs in with its backup.
  Future<void> _useBackup(String server) async {
    final auth = _core!.auth();
    // One that cannot be read is in the way of the one that comes.
    if (_logIn.error?.code == KeyErrorCodes.unreadable) {
      if (!await _logIn.run(auth.discardKeyIdentity) || !mounted) return;
    }
    await _open(server, (draft) => KeyLogInPage(draft: draft));
  }

  /// Whether the key of a key identity is still on this phone.
  bool get _hasKey => _session?.reason == SessionReason.logInAgain;

  /// Whether that key turned out to be no good.
  bool get _keyFailed => switch (_logIn.error?.code) {
    KeyErrorCodes.unreadable || UsirErrorCodes.authKeySuperseded => _hasKey,
    _ => false,
  };

  @override
  Widget build(BuildContext context) {
    final session = _session;
    final userId = session?.userId;
    if (session == null || userId == null) {
      return const Scaffold(body: PageLoading());
    }
    final texts = AccountLocalizations.of(context);
    final (heading, text) = _about(texts, session.reason);
    final server = serverOfAccount(userId);
    return ListenableBuilder(
      listenable: Listenable.merge([_load, _logIn, _humanCheck]),
      builder: (context, _) => StepPage(
        heading: heading,
        intro: text,
        actions: _actions(context, session.reason, server),
        children: [
          if (session.suspension case final suspension?) ...[
            ..._suspension(context, suspension),
            if (session.isSuspended) _appeal(context, suspension, server),
          ],
          if (_isUpToOperator(session.reason)) ?_contact(session, server),
          if (_login case final login?)
            ?_intruder(texts, session.reason, login),
          if (canLogInAgain(session.reason)) ..._method(context, session),
        ],
      ),
    );
  }

  static (String, String) _about(
    AccountLocalizations texts,
    SessionReason? reason,
  ) => switch (reason) {
    SessionReason.loggedOut => (
      texts.accountLoggedOutHeading,
      texts.accountLoggedOutText,
    ),
    SessionReason.logInAgain => (
      texts.accountLogInAgainHeading,
      texts.accountLogInAgainText,
    ),
    SessionReason.accountStopped => (
      texts.accountStoppedHeading,
      texts.accountStoppedText,
    ),
    SessionReason.accountGone => (
      texts.accountGoneHeading,
      texts.accountGoneText,
    ),
    SessionReason.accountDeleted => (
      texts.accountDeletedHeading,
      texts.accountDeletedText,
    ),
    SessionReason.accountSuspended => (
      texts.accountSuspendedHeading,
      texts.accountSuspendedText,
    ),
    SessionReason.takeoverEnded => (
      texts.accountTakeoverEndedHeading,
      texts.accountTakeoverEndedText,
    ),
    _ => (texts.accountDeviceGoneHeading, texts.accountDeviceGoneText),
  };

  /// What to do if somebody else is in the account, where that is possible.
  static Widget? _intruder(
    AccountLocalizations texts,
    SessionReason? reason,
    LoginIdentity login,
  ) {
    final kind = login is LoginIdentity_Key ? 'key' : 'other';
    return switch (reason) {
      SessionReason.deviceGone => NoticeCard(
        tone: Tone.warning,
        title: texts.accountDeviceGoneNotYou,
        text: texts.accountDeviceGoneNotYouText(kind),
      ),
      // Most likely there is nobody: the operator has closed the account.
      SessionReason.accountStopped => NoticeCard(
        title: texts.accountStoppedStillIn,
        text: texts.accountStoppedStillInText(kind),
      ),
      _ => null,
    };
  }

  /// Since when and why the account is suspended, or was before the operator
  /// closed it.
  static List<Widget> _suspension(
    BuildContext context,
    AccountSuspension suspension,
  ) {
    final texts = AccountLocalizations.of(context);
    final AccountSuspension(:reason, :message) = suspension;
    final why =
        reason?.label(context) ??
        (message == null ? texts.accountSuspendedNoReason : null);
    return [
      Section(
        children: [
          SectionRow(
            title: texts.accountSuspendedSince,
            subtitle: fullTime(context, suspension.since),
          ),
          if (why != null)
            SectionRow(title: texts.accountSuspendedReason, subtitle: why),
        ],
      ),
      if (message != null)
        OperatorWords(key: const Key('readOnly.words'), text: message),
    ];
  }

  /// Whether it is the operator who can say why, and change it.
  static bool _isUpToOperator(SessionReason? reason) => switch (reason) {
    SessionReason.accountSuspended ||
    SessionReason.accountStopped ||
    SessionReason.accountGone => true,
    _ => false,
  };

  /// How to reach the operator of [server]. That of the official one is on
  /// the website.
  static Widget? _contact(SessionState session, String server) {
    if (_isOfficial(server)) return null;
    return OwnOperatorContact(
      server: server,
      // The page has done so above what the operator wrote.
      saysNeeds: session.suspension?.message == null,
    );
  }

  /// What the user can do about that.
  static Widget _appeal(
    BuildContext context,
    AccountSuspension suspension,
    String server,
  ) {
    final texts = AccountLocalizations.of(context);
    final until = fullTime(context, suspension.appealUntil);
    return suspension.canAppeal
        ? NoticeCard(
            key: const Key('readOnly.appealing'),
            title: texts.accountAppeal,
            text: [
              _isOfficial(server)
                  ? texts.accountAppealOfficial(until)
                  : texts.accountAppealOwn(until),
              texts.accountAppealKeep,
            ].join('\n\n'),
          )
        : NoticeCard(
            key: const Key('readOnly.appealing'),
            tone: Tone.warning,
            title: texts.accountAppealOver,
            text: texts.accountAppealOverText(until),
          );
  }

  static bool _isOfficial(String server) =>
      server == UsirConstants.officialServerName;

  /// How the account logs in, and what became of the last try.
  List<Widget> _method(BuildContext context, SessionState session) {
    final texts = AccountLocalizations.of(context);
    final server = serverOfAccount(session.userId!);
    final login = _login;
    if (login == null) {
      return [
        if (_isForgotten)
          NoticeCard(
            key: const Key('readOnly.forgotten'),
            text: texts.accountLoginForgotten,
          ),
        if (_load.error case final error?)
          ErrorNotice(
            error: error,
            actions: [
              UsirButton(
                key: const Key('readOnly.retry'),
                label: CommonLocalizations.of(context).commonRetry,
                rank: ButtonRank.plain,
                expand: false,
                onPressed: _loadLogin,
              ),
            ],
          ),
      ];
    }
    final (method, address) = loginOf(login);
    return [
      Section(
        title: texts.accountLogInAgainMethod,
        footer: switch (method) {
          LoginMethod.email || LoginMethod.phone => texts.accountLogInAgainCode,
          LoginMethod.google || LoginMethod.apple => null,
          LoginMethod.key when _hasKey => texts.accountLogInAgainStoredKey,
          LoginMethod.key => texts.accountLogInAgainBackup,
        },
        children: [
          SectionRow(title: texts.accountServer, subtitle: server),
          SectionRow(
            title: loginMethodName(context, method),
            subtitle: address,
          ),
        ],
      ),
      if (_logIn.error case final error?)
        ErrorNotice(
          error: error,
          text: method == LoginMethod.key
              ? storedKeyErrorText(context, error)
              : startAgainErrorText(context, error, method),
        ),
      if (_logIn.error?.code == UsirErrorCodes.authMethodDisabled &&
          !_isUpToOperator(session.reason))
        ?_contact(session, server),
      if (_humanCheck?.done case final done? when _logIn.running)
        ProgressLine(label: texts.accountHumanCheck, value: done),
    ];
  }

  List<Widget> _actions(
    BuildContext context,
    SessionReason? reason,
    String server,
  ) {
    final texts = AccountLocalizations.of(context);
    final login = _login;
    // Whatever became of the account, what is on this phone can be taken along.
    final export = UsirButton(
      key: const Key('readOnly.export'),
      label: BackupLocalizations.of(context).backupReadOnly,
      rank: ButtonRank.secondary,
      onPressed: () => openPage<void>(context, const BackupPage()),
    );
    final remove = UsirButton(
      key: const Key('readOnly.remove'),
      label: SecurityLocalizations.of(context).securityRemoveAccount,
      rank: ButtonRank.secondary,
      onPressed: () => openPage<void>(context, const RemoveAccountPage()),
    );
    // Where the operator says for what they suspend and close accounts, and
    // how to write to them.
    UsirButton? appeal([ButtonRank rank = ButtonRank.plain]) =>
        _isOfficial(server)
        ? UsirButton(
            key: const Key('readOnly.appeal'),
            label: texts.accountAppealHow,
            rank: rank,
            onPressed: () => openWebsite(context, WebsitePage.appeals),
          )
        : null;
    if (reason == SessionReason.accountDeleted ||
        reason == SessionReason.accountGone) {
      return [
        export,
        remove,
        if (reason == SessionReason.accountGone) ?appeal(),
      ];
    }
    return [
      if (reason == SessionReason.accountSuspended)
        ?appeal(ButtonRank.primary)
      else if (_keyFailed)
        UsirButton(
          key: const Key('readOnly.backup'),
          label: texts.accountLogInWithBackup,
          busy: _logIn.running,
          onPressed: () => _useBackup(server),
        )
      else if (!_isForgotten)
        UsirButton(
          key: const Key('readOnly.logIn'),
          label: texts.accountLogInAgain,
          busy: _logIn.running,
          onPressed: login == null ? null : () => _go(server, login),
        ),
      export,
      if (_isForgotten) remove,
      if (reason == SessionReason.accountStopped) ?appeal(),
    ];
  }
}
