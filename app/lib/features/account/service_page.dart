// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/opened_links.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'human_check.dart';
import 'invite_code_field.dart';
import 'l10n/account_localizations.dart';
import 'login_draft.dart';
import 'login_texts.dart';

/// Signs up or logs in with a Google or Apple account: with the component
/// that this phone has for the service, or else on the service's page in the
/// browser. When there is neither, it says to use another way.
class ServicePage extends StatefulWidget {
  const ServicePage({super.key, required this.draft, required this.service});

  /// The login.
  final LoginDraft draft;

  /// Google or Apple.
  final LoginService service;

  @override
  State<ServicePage> createState() => _ServicePageState();
}

/// How far the login has come.
sealed class _Progress {
  const _Progress();
}

/// The user goes to the service next, once more when there is an [error].
class _Start extends _Progress {
  const _Start([this.error]);

  /// Why what the service answered was of no use.
  final UsirError? error;
}

/// The page of the service is open in the browser.
class _InBrowser extends _Progress {
  const _InBrowser(this.url);

  /// Its address.
  final String url;
}

/// There is no way to the service on this phone.
class _NoWay extends _Progress {
  const _NoWay();
}

/// The component of the phone gave a token for the account that the user has
/// just chosen in it.
class _Token extends _Progress {
  const _Token(this.idToken);

  final String idToken;
}

/// A link brought an answer, which the core library keeps. It can be about
/// somebody else's account: whoever sees it on its way can put another one
/// in its place.
class _Answer extends _Progress {
  const _Answer(this.email);

  /// The email address of the account, if the service gave it.
  final String? email;
}

class _ServicePageState extends State<ServicePage> {
  /// Going to the service.
  final _ask = UserAction();
  final _logIn = UserAction();
  HumanCheck? _humanCheck;
  Stream<LinkTarget_LoginCallback>? _answers;
  StreamSubscription<LinkTarget_LoginCallback>? _subscription;
  _Progress _progress = const _Start();
  bool _loggedIn = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _humanCheck ??= HumanCheck(
      CoreScope.of(context),
      server: widget.draft.server.serverName,
      method: serviceMethod(widget.service),
    );
    final answers = OpenedLinks.loginAnswersOf(context);
    if (identical(answers, _answers)) return;
    _answers = answers;
    _subscription?.cancel();
    _subscription = answers.listen(_take, onError: _takeError);
  }

  @override
  void dispose() {
    _ask.dispose();
    _logIn.dispose();
    _humanCheck?.dispose();
    _subscription?.cancel();
    super.dispose();
  }

  void _take(LinkTarget_LoginCallback answer) {
    if (_logIn.running || _loggedIn) return;
    setState(() => _progress = _Answer(answer.email));
  }

  void _takeError(Object error) {
    // Only while the user is at the service: otherwise the link is an old one.
    final asked = _ask.running || _progress is _InBrowser;
    if (error is UsirError && asked) setState(() => _progress = _Start(error));
  }

  /// Sends the user to the service with [ask], which gives how far they got.
  Future<void> _goToService(
    Future<_Progress> Function(SystemServices system) ask,
  ) async {
    final system = SystemScope.of(context);
    final before = _progress;
    late _Progress next;
    final went = await _ask.run(() async => next = await ask(system));
    // The answer can have come with a link before the page of the service
    // said what became of it.
    if (!went || !mounted || !identical(_progress, before)) return;
    setState(() => _progress = next);
    if (next case _Token(:final idToken)) await _go(idToken);
  }

  Future<void> _start() {
    final auth = CoreScope.of(context).auth();
    setState(() => _progress = const _Start());
    return _goToService((system) async {
      final prompt = await auth.startServiceLogin(
        server: widget.draft.server.serverName,
        service: widget.service,
      );
      final answer = await system.logInToService(
        widget.service,
        nonce: prompt.nonce,
      );
      return switch (answer) {
        ServiceToken(:final idToken) => _Token(idToken),
        ServiceClosed() => const _Start(),
        NoServiceComponent() => switch (prompt.url) {
          final url? => await _openPage(system, url),
          null => const _NoWay(),
        },
      };
    });
  }

  /// Opens the page of the same login once more: whichever of the two pages
  /// the user finishes on, the answer counts.
  Future<void> _openAgain(String url) =>
      _goToService((system) => _openPage(system, url));

  static Future<_Progress> _openPage(SystemServices system, String url) async =>
      switch (await system.openLoginPage(url)) {
        LoginPage.opened => _InBrowser(url),
        LoginPage.closed => const _Start(),
        LoginPage.noBrowser => const _NoWay(),
      };

  /// Logs in with [idToken], or with the answer that came with a link.
  Future<void> _go(String? idToken) async {
    final auth = CoreScope.of(context).auth();
    final draft = widget.draft;
    final went = await _logIn.run(
      () async => draft.onLoggedIn(
        await auth.logInWithService(
          idToken: idToken,
          inviteCode: draft.givenInviteCode,
        ),
      ),
    );
    if (!mounted) return;
    final error = _logIn.error;
    if (error != null && _needsNewAnswer.contains(error.code)) {
      _logIn.clear();
      setState(() => _progress = _Start(error));
    } else {
      setState(() => _loggedIn = went);
    }
  }

  /// The errors after which the user has to go to the service again, or
  /// choose another account there. After the others the same answer will do.
  static const _needsNewAnswer = {
    UsirErrorCodes.authOidcTokenInvalid,
    UsirErrorCodes.authOidcNonceMismatch,
    UsirErrorCodes.authMethodDisabled,
    LoginErrorCodes.invalidInput,
    LoginErrorCodes.otherAccount,
    LoginErrorCodes.deactivated,
  };

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_ask, _logIn, _humanCheck]),
    builder: (context, _) {
      final texts = AccountLocalizations.of(context);
      final name = serviceName(context, widget.service);
      final method = serviceMethod(widget.service);
      final progress = _progress;
      return StepPage(
        heading: progress is _Answer
            ? texts.accountServiceAskHeading
            : texts.accountWithService(name),
        intro: switch (progress) {
          _Start() => texts.accountServiceIntro(name),
          _InBrowser() => texts.accountServiceInBrowser(name),
          _NoWay() || _Token() || _Answer() => null,
        },
        actions: _actions(texts, progress),
        children: [
          if (progress is _NoWay)
            NoticeCard(text: texts.accountServiceNoWay(name)),
          if (progress case _Answer(:final email)) ...[
            Section(
              children: [
                if (email != null)
                  SectionRow(
                    title: loginMethodName(context, method),
                    subtitle: email,
                  ),
                SectionRow(
                  title: texts.accountServer,
                  subtitle: widget.draft.server.serverName,
                ),
              ],
            ),
            NoticeCard(
              tone: Tone.warning,
              text: email == null
                  ? texts.accountServiceUnknown(name)
                  : texts.accountServiceAsk,
            ),
          ],
          if (widget.draft.server.inviteCodeRequired &&
              progress is! _InBrowser &&
              progress is! _NoWay)
            InviteCodeField(
              draft: widget.draft,
              enabled: !_busy,
              onChanged: _logIn.clear,
            ),
          if (_ask.error case final error?)
            ErrorNotice(
              error: error,
              text: startErrorText(context, error, method),
            )
          else if (_logInError case final error?)
            ErrorNotice(
              error: error,
              text: serviceErrorText(context, error, widget.service),
            ),
          if (_humanCheck?.done case final done? when _logIn.running)
            ProgressLine(label: texts.accountHumanCheck, value: done),
        ],
      );
    },
  );

  /// Goes back to the page with all the ways of logging in.
  Widget _otherWay(AccountLocalizations texts, ButtonRank rank) => UsirButton(
    key: const Key('service.otherWay'),
    label: texts.accountServiceOtherWay,
    rank: rank,
    onPressed: () => closePage(context),
  );

  bool get _busy => _ask.running || _logIn.running || _loggedIn;

  UsirError? get _logInError => switch (_progress) {
    _Start(:final error) => error,
    _ => _logIn.error,
  };

  List<Widget> _actions(AccountLocalizations texts, _Progress progress) =>
      switch (progress) {
        _Start() => [
          UsirButton(
            key: const Key('service.go'),
            label: CommonLocalizations.of(context).commonNext,
            busy: _busy,
            onPressed: _start,
          ),
        ],
        _InBrowser(:final url) => [
          UsirButton(
            key: const Key('service.openAgain'),
            label: texts.accountServiceOpenAgain,
            rank: ButtonRank.secondary,
            busy: _busy,
            onPressed: () => _openAgain(url),
          ),
          _otherWay(texts, ButtonRank.plain),
        ],
        _NoWay() => [_otherWay(texts, ButtonRank.primary)],
        _Token(:final idToken) => [
          UsirButton(
            key: const Key('service.logIn'),
            label: texts.accountLogIn,
            busy: _busy,
            onPressed: () => _go(idToken),
          ),
        ],
        _Answer() => [
          UsirButton(
            key: const Key('service.logIn'),
            label: texts.accountLogIn,
            busy: _busy,
            onPressed: () => _go(null),
          ),
          UsirButton(
            key: const Key('service.notMine'),
            label: texts.accountServiceNotMine,
            rank: ButtonRank.plain,
            onPressed: _busy
                ? null
                : () {
                    _logIn.clear();
                    setState(() => _progress = const _Start());
                  },
          ),
        ],
      };
}
