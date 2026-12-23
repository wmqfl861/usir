// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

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
import 'service_visit.dart';

/// Signs up or logs in with a Google or Apple account: with the component
/// that this phone has for the service, or else on the service's page in the
/// browser. When there is neither, it says to use another way, unless the
/// account has no other ([LoginDraft.isAgain]).
class ServicePage extends StatefulWidget {
  const ServicePage({super.key, required this.draft, required this.service});

  /// The login.
  final LoginDraft draft;

  /// Google or Apple.
  final LoginService service;

  @override
  State<ServicePage> createState() => _ServicePageState();
}

class _ServicePageState extends State<ServicePage> {
  late final _visit = ServiceVisit(
    service: widget.service,
    begin: () => CoreScope.of(context).auth().startServiceLogin(
      server: widget.draft.server.serverName,
      service: widget.service,
    ),
    takesAnswers: () => !_logIn.running && !_loggedIn,
  );
  final _logIn = UserAction();
  HumanCheck? _humanCheck;
  bool _loggedIn = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _humanCheck ??= HumanCheck(
      CoreScope.of(context),
      server: widget.draft.server.serverName,
      method: serviceMethod(widget.service),
    );
    _visit.listenTo(OpenedLinks.loginAnswersOf(context));
  }

  @override
  void dispose() {
    _visit.dispose();
    _logIn.dispose();
    _humanCheck?.dispose();
    super.dispose();
  }

  Future<void> _start() async {
    final idToken = await _visit.go(SystemScope.of(context));
    if (idToken != null && mounted) await _go(idToken);
  }

  /// Logs in with [idToken], or with the answer that came with a link.
  Future<void> _go(String? idToken) async {
    final auth = CoreScope.of(context).auth();
    final draft = widget.draft;
    final went = await _logIn.run(() async {
      final outcome = await auth.logInWithService(
        idToken: idToken,
        inviteCode: draft.givenInviteCode,
      );
      draft.onLoggedIn(LoggedIn(outcome));
    });
    if (!mounted) return;
    final error = _logIn.error;
    if (error != null && _needsNewAnswer.contains(error.code)) {
      _logIn.clear();
      _visit.progress = ServiceNext(error);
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
    listenable: Listenable.merge([_visit, _logIn, _humanCheck]),
    builder: (context, _) {
      final texts = AccountLocalizations.of(context);
      final name = serviceName(context, widget.service);
      final method = serviceMethod(widget.service);
      final isAgain = widget.draft.isAgain;
      final progress = _visit.progress;
      return StepPage(
        heading: progress is ServiceAnswered
            ? texts.accountServiceAskHeading
            : texts.accountWithService(name),
        intro: switch (progress) {
          ServiceNext() => texts.accountServiceIntro(name),
          ServiceInBrowser() =>
            isAgain
                ? texts.accountReauthServiceInBrowser(name)
                : texts.accountServiceInBrowser(name),
          ServiceNoWay() || ServiceGaveToken() || ServiceAnswered() => null,
        },
        actions: _actions(texts, progress),
        children: [
          if (progress is ServiceNoWay)
            NoticeCard(
              text: isAgain
                  ? texts.accountReauthServiceNoWay(name)
                  : texts.accountServiceNoWay(name),
            ),
          if (progress case ServiceAnswered(:final email)) ...[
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
          if (widget.draft.asksForInviteCode &&
              progress is! ServiceInBrowser &&
              progress is! ServiceNoWay)
            InviteCodeField(
              draft: widget.draft,
              enabled: !_busy,
              onChanged: _logIn.clear,
            ),
          if (_visit.error case final error?)
            ErrorNotice(
              error: error,
              text: isAgain
                  ? startAgainErrorText(context, error, method)
                  : startErrorText(context, error, method),
            )
          else if (_logInError case final error?)
            ErrorNotice(
              error: error,
              text: isAgain
                  ? logInAgainErrorText(context, error, method)
                  : serviceErrorText(context, error, widget.service),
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

  bool get _busy => _visit.running || _logIn.running || _loggedIn;

  UsirError? get _logInError => switch (_visit.progress) {
    ServiceNext(:final error) => error,
    _ => _logIn.error,
  };

  List<Widget> _actions(AccountLocalizations texts, ServiceProgress progress) =>
      switch (progress) {
        ServiceNoWay() when !widget.draft.isAgain => [
          _otherWay(texts, ButtonRank.primary),
        ],
        ServiceNext() || ServiceNoWay() => [
          UsirButton(
            key: const Key('service.go'),
            label: CommonLocalizations.of(context).commonNext,
            busy: _busy,
            onPressed: _start,
          ),
        ],
        ServiceInBrowser(:final url) => [
          UsirButton(
            key: const Key('service.openAgain'),
            label: texts.accountServiceOpenAgain,
            rank: ButtonRank.secondary,
            busy: _busy,
            onPressed: () => _visit.openAgain(SystemScope.of(context), url),
          ),
          if (!widget.draft.isAgain) _otherWay(texts, ButtonRank.plain),
        ],
        ServiceGaveToken(:final idToken) => [
          UsirButton(
            key: const Key('service.logIn'),
            label: texts.accountLogIn,
            busy: _busy,
            onPressed: () => _go(idToken),
          ),
        ],
        ServiceAnswered() => [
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
                    _visit.progress = const ServiceNext();
                  },
          ),
        ],
      };
}
