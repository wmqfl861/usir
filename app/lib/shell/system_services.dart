// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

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

  /// Keeps what the screen shows out of screenshots, recordings and the
  /// list of recent apps, or stops doing so, as far as the system lets an
  /// app do that: iOS only lets it cover the screen while somebody records
  /// or mirrors it, and in the list of recent apps. Done when it is in
  /// effect; never fails. Pages use [SecretScreen] for this, which keeps
  /// count of them.
  Future<void> hideScreen({required bool hide});
}

/// A phone that has none of it.
class NoSystemServices implements SystemServices {
  const NoSystemServices();

  @override
  Future<bool> openInBrowser(String url) async => false;

  @override
  Future<void> hideScreen({required bool hide}) async {}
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

/// A page that shows or asks for something that must not leave the phone,
/// such as the 12 words of a key: while it is open, the screen is hidden
/// from screenshots and recordings ([SystemServices.hideScreen]), and the
/// page appears once that is so. It stays hidden while another page is on
/// top.
class SecretScreen extends StatefulWidget {
  const SecretScreen({super.key, required this.child});

  /// The page.
  final Widget child;

  @override
  State<SecretScreen> createState() => _SecretScreenState();
}

class _SecretScreenState extends State<SecretScreen> {
  /// How many are open, as one can lead to the next.
  static int _open = 0;

  /// Hides the screen for all of them.
  static Future<void>? _hiding;

  SystemServices? _system;
  bool _hidden = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_system != null) return;
    final system = _system = SystemScope.of(context);
    if (_open++ == 0) _hiding = system.hideScreen(hide: true);
    _hiding!.then((_) {
      if (mounted) setState(() => _hidden = true);
    });
  }

  @override
  void dispose() {
    if (--_open == 0) _system!.hideScreen(hide: false);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      _hidden ? widget.child : const Scaffold();
}
