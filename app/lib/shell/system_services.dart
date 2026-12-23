// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

/// What the pages need from the phone, beyond what Flutter gives and the
/// core library does on its own. WP9 implements it in `lib/platform/`; tests
/// have a stand-in (`FakeSystem` in `test/support/`), and until then the app
/// runs on [NoSystemServices].
///
/// Every function says when this phone does not have the thing, and the
/// page then shows another way: no function here is there on every phone.
abstract interface class SystemServices {
  /// Opens [url], an `https` address, in the user's browser. False when
  /// nothing on this phone opens it.
  Future<bool> openInBrowser(String url);
}

/// A phone that has none of it.
class NoSystemServices implements SystemServices {
  const NoSystemServices();

  @override
  Future<bool> openInBrowser(String url) async => false;
}

/// Hands the services of the phone to the widgets below.
class SystemScope extends InheritedWidget {
  const SystemScope({super.key, required this.system, required super.child});

  /// The services.
  final SystemServices system;

  /// The services of the nearest [SystemScope].
  static SystemServices of(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<SystemScope>();
    assert(scope != null, 'no SystemScope above this widget');
    return scope!.system;
  }

  @override
  bool updateShouldNotify(SystemScope oldWidget) =>
      !identical(system, oldWidget.system);
}
