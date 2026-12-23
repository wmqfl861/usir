// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/widgets.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/error.dart';
import '../features/account/login_texts.dart';
import 'core_scope.dart';
import 'system_services.dart';

/// Hands the links that open the app ([SystemServices.openedLinks]) to the
/// core library, which says what they are.
///
/// Only the answers of login services go on from here so far, to the page
/// that waits for one ([loginAnswersOf]).
class OpenedLinks extends StatefulWidget {
  const OpenedLinks({super.key, required this.child});

  /// The app.
  final Widget child;

  /// The answers of the login service that the user is logging in to in the
  /// browser. An error is a [UsirError]: the service sent the user back
  /// without letting them in. What comes while nobody listens is lost; the
  /// core library knows which answers belong to a login that is under way.
  static Stream<LinkTarget_LoginCallback> loginAnswersOf(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<_LinksScope>();
    assert(scope != null, 'no OpenedLinks above this widget');
    return scope!.loginAnswers;
  }

  @override
  State<OpenedLinks> createState() => _OpenedLinksState();
}

class _OpenedLinksState extends State<OpenedLinks> {
  final _loginAnswers = StreamController<LinkTarget_LoginCallback>.broadcast();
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
    _loginAnswers.close();
    super.dispose();
  }

  Future<void> _open(String link) async {
    final core = CoreScope.of(context);
    try {
      final target = await core.openLink(
        link: link,
        entry: const LinkEntry.opened(),
      );
      if (target is LinkTarget_LoginCallback && mounted) {
        _loginAnswers.add(target);
      }
    } on UsirError catch (error) {
      if (error.code == LoginErrorCodes.serviceFailed && mounted) {
        _loginAnswers.addError(error);
      }
    }
  }

  @override
  Widget build(BuildContext context) =>
      _LinksScope(loginAnswers: _loginAnswers.stream, child: widget.child);
}

class _LinksScope extends InheritedWidget {
  const _LinksScope({required this.loginAnswers, required super.child});

  final Stream<LinkTarget_LoginCallback> loginAnswers;

  @override
  bool updateShouldNotify(_LinksScope oldWidget) => false;
}
