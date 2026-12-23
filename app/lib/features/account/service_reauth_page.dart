// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/navigation.dart';
import '../../shell/opened_links.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';
import 'login_texts.dart';
import 'reauth.dart';
import 'service_visit.dart';

/// The second verification of an account that logs in with Google or Apple:
/// what the user is about to confirm, then the login there, after which the
/// core library does it and the page closes. See [verifyAgain].
///
/// Nobody has to look whose account the answer is about, as with a login:
/// the server takes only the one that this account logs in with.
class ServiceReauthPage extends StatefulWidget {
  const ServiceReauthPage({
    super.key,
    required this.reauth,
    required this.texts,
    this.onVerify,
  });

  /// The verification.
  final Reauth reauth;

  /// What it is for.
  final ReauthTexts texts;

  /// Hears of every try, which ends without an error once it is done.
  final void Function(Future<void> verifying)? onVerify;

  @override
  State<ServiceReauthPage> createState() => _ServiceReauthPageState();
}

class _ServiceReauthPageState extends State<ServiceReauthPage> {
  late final (LoginService, String?) _account = switch (widget.reauth
      .identity()) {
    LoginIdentity_Google(:final email) => (LoginService.google, email),
    LoginIdentity_Apple(:final email) => (LoginService.apple, email),
    LoginIdentity_Email() || LoginIdentity_Phone() || LoginIdentity_Key() =>
      throw ArgumentError('this account does not log in with a service'),
  };

  late final _visit = ServiceVisit(
    service: _account.$1,
    begin: widget.reauth.startService,
    takesAnswers: () => !_verify.running && !_isDone,
  )..addListener(_onVisit);

  /// Showing the core library what the service answered.
  final _verify = UserAction();

  /// The last step of the visit that this page has acted on.
  ServiceProgress? _seen;

  bool _isDone = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _visit.listenTo(OpenedLinks.loginAnswersOf(context));
  }

  @override
  void dispose() {
    _visit.dispose();
    _verify.dispose();
    super.dispose();
  }

  /// Goes on by itself once there is an answer.
  void _onVisit() {
    final progress = _visit.progress;
    if (identical(progress, _seen)) return;
    _seen = progress;
    if (progress is ServiceGaveToken || progress is ServiceAnswered) _go();
  }

  Future<void> _go() async {
    final idToken = switch (_visit.progress) {
      ServiceGaveToken(:final idToken) => idToken,
      _ => null,
    };
    _isDone = await _verify.run(() {
      final verifying = widget.reauth.verifyWithService(idToken: idToken);
      widget.onVerify?.call(verifying);
      return verifying;
    });
    if (!mounted) return;
    if (_isDone) return closePageOf(context);
    final error = _verify.error;
    if (error != null && _needsNewAnswer.contains(error.code)) {
      _verify.clear();
      _visit.progress = ServiceNext(error);
    }
  }

  /// The errors after which the user has to go to the service again. After
  /// the others the same answer will do.
  static const _needsNewAnswer = {
    UsirErrorCodes.authOidcTokenInvalid,
    UsirErrorCodes.authOidcNonceMismatch,
    UsirErrorCodes.authReauthWrongAccount,
    LoginErrorCodes.invalidInput,
  };

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_visit, _verify]),
    builder: (context, _) {
      final texts = AccountLocalizations.of(context);
      final (service, email) = _account;
      final name = serviceName(context, service);
      final progress = _visit.progress;
      final error = _visit.error ?? _answerError;
      return PopScope(
        // Whoever leaves in between does not learn whether it was done.
        canPop: !_verify.running,
        child: StepPage(
          heading: widget.texts.heading,
          intro: progress is ServiceInBrowser
              ? texts.accountReauthServiceInBrowser(name)
              : widget.texts.intro,
          actions: [_button(texts, name, progress)],
          children: [
            if (progress is ServiceNoWay)
              NoticeCard(
                tone: Tone.warning,
                text: texts.accountReauthServiceNoWay(name),
              )
            else
              Section(
                footer: texts.accountReauthService(name),
                children: [
                  SectionRow(
                    title: loginMethodName(context, serviceMethod(service)),
                    subtitle: email,
                  ),
                ],
              ),
            if (error != null)
              ErrorNotice(
                error: error,
                text: _describe(context, error, name, email),
              ),
          ],
        ),
      );
    },
  );

  Widget _button(
    AccountLocalizations texts,
    String name,
    ServiceProgress progress,
  ) {
    final system = SystemScope.of(context);
    return switch (progress) {
      ServiceNext() || ServiceNoWay() => UsirButton(
        key: const Key('service.go'),
        label: texts.accountReauthServiceGo(name),
        busy: _visit.running,
        onPressed: () => _visit.go(system),
      ),
      ServiceInBrowser(:final url) => UsirButton(
        key: const Key('service.openAgain'),
        label: texts.accountServiceOpenAgain,
        rank: ButtonRank.secondary,
        busy: _visit.running,
        onPressed: () => _visit.openAgain(system, url),
      ),
      ServiceGaveToken() || ServiceAnswered() => UsirButton(
        key: const Key('reauth.go'),
        label: widget.texts.action,
        busy: _verify.running,
        onPressed: _go,
      ),
    };
  }

  UsirError? get _answerError => switch (_visit.progress) {
    ServiceNext(:final error) => error,
    _ => _verify.error,
  };

  String _describe(
    BuildContext context,
    UsirError error,
    String name,
    String? email,
  ) {
    final texts = AccountLocalizations.of(context);
    return widget.texts.describe?.call(context, error) ??
        switch (error.code) {
          LoginErrorCodes.serviceFailed => texts.accountErrorReauthFailed(name),
          UsirErrorCodes.authOidcTokenInvalid ||
          UsirErrorCodes.authOidcNonceMismatch =>
            texts.accountErrorReauthAnswer(name),
          LoginErrorCodes.invalidInput => texts.accountErrorServiceExpired,
          UsirErrorCodes.authReauthWrongAccount =>
            email == null
                ? texts.accountErrorReauthOther(name)
                : texts.accountErrorReauthOtherThan(name, email),
          _ => errorText(context, error),
        };
  }
}
