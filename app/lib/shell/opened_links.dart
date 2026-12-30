// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/widgets.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/error.dart';
import '../features/account/login_texts.dart';
import 'core_scope.dart';
import 'system_services.dart';

/// Hands the links that open the app ([SystemServices.openedLinks]) to the
/// core library, which says what they are: the answers of login services go
/// to the page that waits for one ([loginAnswersOf]), and the others wait
/// until the account is there and the tabs follow them ([waitingOf],
/// `FollowOpenedLinks`).
class OpenedLinks extends StatefulWidget {
  const OpenedLinks({super.key, required this.child});

  /// The app.
  final Widget child;

  /// The answers of the login service that the user is logging in to in the
  /// browser. The core library knows which ones belong to a login that is
  /// under way.
  static LoginAnswers loginAnswersOf(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<_LinksScope>();
    assert(scope != null, 'no OpenedLinks above this widget');
    return scope!.loginAnswers;
  }

  /// The link that the user opened last, until somebody follows it: who does
  /// sets this to null. The page before the login says that one waits.
  static ValueNotifier<String?> waitingOf(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<_LinksScope>();
    assert(scope != null, 'no OpenedLinks above this widget');
    return scope!.waiting;
  }

  @override
  State<OpenedLinks> createState() => _OpenedLinksState();
}

class _OpenedLinksState extends State<OpenedLinks> {
  final _loginAnswers = LoginAnswers._();
  final _waiting = ValueNotifier<String?>(null);
  SystemServices? _system;
  StreamSubscription<String>? _links;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final system = SystemScope.of(context);
    if (identical(system, _system)) return;
    _system = system;
    _links?.cancel();
    _links = system.openedLinks.listen(_open);
  }

  @override
  void dispose() {
    _links?.cancel();
    _loginAnswers._heard.close();
    _waiting.dispose();
    super.dispose();
  }

  Future<void> _open(String link) async {
    final core = CoreScope.of(context);
    try {
      final target = await core.openLink(
        link: link,
        entry: const LinkEntry.opened(),
      );
      if (!mounted) return;
      switch (target) {
        case LinkTarget_LoginCallback():
          _loginAnswers._add(target);
        // Nobody logs in with it (any more).
        case LinkTarget_NotHere(kind: LinkKind.loginCallback):
          break;
        default:
          _waiting.value = link;
      }
    } on UsirError catch (error) {
      if (!mounted) return;
      if (error.code == LoginErrorCodes.serviceFailed) {
        _loginAnswers._addError(error);
      } else {
        // Whoever follows it says what is wrong.
        _waiting.value = link;
      }
    }
  }

  @override
  Widget build(BuildContext context) => _LinksScope(
    loginAnswers: _loginAnswers,
    waiting: _waiting,
    child: widget.child,
  );
}

/// What the login services answer ([OpenedLinks.loginAnswersOf]). An error is
/// a [UsirError]: the service sent the user back without letting them in.
class LoginAnswers {
  LoginAnswers._();

  final _heard = StreamController<LinkTarget_LoginCallback>.broadcast();
  Future<LinkTarget_LoginCallback>? _missed;

  /// Those that come from now on.
  Stream<LinkTarget_LoginCallback> get stream => _heard.stream;

  /// The last one that came while no page listened, if there is one, and only
  /// once. It may be what has started the app, for the page that goes on with
  /// a login from before that. For any other page it is an old one.
  Future<LinkTarget_LoginCallback>? takeMissed() {
    final missed = _missed;
    _missed = null;
    return missed;
  }

  void _add(LinkTarget_LoginCallback answer) =>
      _heard.hasListener ? _heard.add(answer) : _missed = Future.value(answer);

  void _addError(UsirError error) => _heard.hasListener
      ? _heard.addError(error)
      : _missed = (Future.error(error)..ignore());
}

class _LinksScope extends InheritedWidget {
  const _LinksScope({
    required this.loginAnswers,
    required this.waiting,
    required super.child,
  });

  final LoginAnswers loginAnswers;
  final ValueNotifier<String?> waiting;

  @override
  bool updateShouldNotify(_LinksScope oldWidget) => false;
}
