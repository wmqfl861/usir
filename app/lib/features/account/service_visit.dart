// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../shell/opened_links.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';

/// The way of the user to Google or Apple and back: with the component that
/// this phone has for the service, or else on the service's page in the
/// browser. What the answer is good for is up to the page that sends them.
class ServiceVisit extends ChangeNotifier {
  /// A visit to [service]. It has not begun, or the user has been on its page
  /// [url] since before the app was closed. [begin] asks the core library for
  /// what the service gets to know; [takesAnswers] says whether an answer
  /// that comes with a link is still of use.
  ServiceVisit({
    required this.service,
    required this._begin,
    required this._takesAnswers,
    String? url,
  }) : _progress = url == null ? const ServiceNext() : ServiceInBrowser(url) {
    _ask.addListener(notifyListeners);
  }

  /// Google or Apple.
  final LoginService service;

  final Future<ServicePrompt> Function() _begin;
  final bool Function() _takesAnswers;

  /// Going to the service.
  final _ask = UserAction();
  LoginAnswers? _answers;
  StreamSubscription<LinkTarget_LoginCallback>? _subscription;
  ServiceProgress _progress;
  bool _disposed = false;

  /// How far the user has come. The page sets it back when the answer was of
  /// no use.
  ServiceProgress get progress => _progress;
  set progress(ServiceProgress value) {
    if (_disposed) return;
    _progress = value;
    notifyListeners();
  }

  /// Whether the user is on the way to the service.
  bool get running => _ask.running;

  /// Why they did not get there.
  UsirError? get error => _ask.error;

  /// Takes the answers that come with links from [answers]
  /// ([OpenedLinks.loginAnswersOf]). When the user is at the service already,
  /// the one with which the app has started is theirs as well.
  void listenTo(LoginAnswers answers) {
    if (identical(answers, _answers)) return;
    _answers = answers;
    _subscription?.cancel();
    _subscription = answers.stream.listen(_take, onError: _takeError);
    if (_progress is ServiceInBrowser) {
      answers.takeMissed()?.then(_take, onError: _takeError);
    }
  }

  void _take(LinkTarget_LoginCallback answer) {
    if (_takesAnswers()) progress = ServiceAnswered(answer.email);
  }

  void _takeError(Object error) {
    // Only while the user is at the service: otherwise the link is an old one.
    final asked = _ask.running || _progress is ServiceInBrowser;
    if (error is UsirError && asked) progress = ServiceNext(error);
  }

  /// Sends the user to the service. Gives the token when they come straight
  /// back with one; [progress] says everything else.
  Future<String?> go(SystemServices system) {
    progress = const ServiceNext();
    return _go(() async {
      final prompt = await _begin();
      final answer = await system.logInToService(service, nonce: prompt.nonce);
      return switch (answer) {
        ServiceToken(:final idToken) => ServiceGaveToken(idToken),
        ServiceClosed() => const ServiceNext(),
        NoServiceComponent() => switch (prompt.url) {
          final url? => await _openPage(system, url),
          null => const ServiceNoWay(),
        },
      };
    });
  }

  /// Opens the page [url] of the same visit once more: whichever of the two
  /// pages the user finishes on, the answer counts.
  Future<void> openAgain(SystemServices system, String url) =>
      _go(() => _openPage(system, url));

  Future<String?> _go(Future<ServiceProgress> Function() ask) async {
    final before = _progress;
    late ServiceProgress next;
    final went = await _ask.run(() async => next = await ask());
    // The answer can have come with a link before the page of the service
    // said what became of it.
    if (!went || _disposed || !identical(_progress, before)) return null;
    progress = next;
    return switch (next) {
      ServiceGaveToken(:final idToken) => idToken,
      _ => null,
    };
  }

  static Future<ServiceProgress> _openPage(
    SystemServices system,
    String url,
  ) async => switch (await system.openLoginPage(url)) {
    LoginPage.opened => ServiceInBrowser(url),
    LoginPage.closed => const ServiceNext(),
    LoginPage.noBrowser => const ServiceNoWay(),
  };

  @override
  void dispose() {
    _disposed = true;
    _ask.dispose();
    _subscription?.cancel();
    super.dispose();
  }
}

/// How far a [ServiceVisit] has come.
sealed class ServiceProgress {
  const ServiceProgress();
}

/// The user goes to the service next, once more when there is an [error].
class ServiceNext extends ServiceProgress {
  const ServiceNext([this.error]);

  /// Why what the service answered was of no use.
  final UsirError? error;
}

/// The page of the service is open in the browser.
class ServiceInBrowser extends ServiceProgress {
  const ServiceInBrowser(this.url);

  /// Its address.
  final String url;
}

/// There is no way to the service on this phone.
class ServiceNoWay extends ServiceProgress {
  const ServiceNoWay();
}

/// The component of the phone gave a token for the account that the user has
/// just chosen in it.
class ServiceGaveToken extends ServiceProgress {
  const ServiceGaveToken(this.idToken);

  /// The token.
  final String idToken;
}

/// A link brought an answer, which the core library keeps. It can be about
/// somebody else's account: whoever sees it on its way can put another one
/// in its place.
class ServiceAnswered extends ServiceProgress {
  const ServiceAnswered(this.email);

  /// The email address of the account, if the service gave it.
  final String? email;
}
