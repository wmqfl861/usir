// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../design/design.dart';
import '../features/security/l10n/security_localizations.dart';
import '../features/security/locked_page.dart';
import 'system_services.dart';

/// Has the user show that this phone is theirs, before something that nobody
/// else who holds the unlocked phone may do; `core/usir-ffi/src/api/
/// security.rs` has the list ("The app lock"). [reason] is what the dialog of
/// the system says. True when they did, and on a phone without a screen
/// lock, which has nothing to ask them for.
Future<bool> confirmOwner(
  BuildContext context, {
  required String reason,
}) async => await AppLock.ask(context, reason: reason) != OwnerCheck.closed;

/// The app lock: with it on, the user sees nothing of the app until they have
/// unlocked it the way they unlock the phone, when it starts and whenever it
/// comes back from the background. It keeps other people from looking at the
/// app; the archive is open all the same, and messages keep coming.
///
/// It goes above the app's frame, where it hears of the back button before
/// the pages do, and an [AppLockCover] goes around the pages. They stay as
/// they are underneath, so that the user finds what they were typing.
class AppLock extends StatefulWidget {
  const AppLock({super.key, required this.isOn, required this.child});

  /// Whether the user has turned it on; null before the core library has said
  /// so, and until then there is nothing to see either.
  final bool? isOn;

  /// The app's frame.
  final Widget child;

  /// Has the user show that this phone is theirs, and says how that went; see
  /// [confirmOwner]. While one dialog is open, asking for another one is of
  /// no use.
  static Future<OwnerCheck> ask(
    BuildContext context, {
    required String reason,
  }) {
    final scope = context.getInheritedWidgetOfExactType<_LockScope>();
    assert(scope != null, 'no AppLock above this widget');
    return scope!.lock._ask(reason);
  }

  @override
  State<AppLock> createState() => _AppLockState();
}

/// What the user sees.
enum _Screen { nothing, lock, pages }

class _AppLockState extends State<AppLock> with WidgetsBindingObserver {
  SystemServices? _system;

  /// Whether the user has shown that this phone is theirs since the app was
  /// last in the background. They do that before they turn the lock on, too,
  /// so it does not lock them out at once.
  bool _letIn = false;

  /// Whether the dialog of the system is open.
  bool _asking = false;

  /// Whether the app went to the background meanwhile. It is the dialog that
  /// does so on some phones, and otherwise the user leaves and closes it.
  bool _leftWhileAsking = false;

  /// Whether the list of recent apps does not show what is in the app.
  bool _hidden = false;

  _Screen get _screen => switch (widget.isOn) {
    null => _Screen.nothing,
    true when !_letIn => _Screen.lock,
    _ => _Screen.pages,
  };

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _system = SystemScope.of(context);
    _hide();
  }

  @override
  void didUpdateWidget(AppLock oldWidget) {
    super.didUpdateWidget(oldWidget);
    _hide();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  void _hide() {
    final hide = widget.isOn;
    if (hide == null || hide == _hidden) return;
    _hidden = hide;
    _system!.hideInRecentApps(hide: hide);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    switch (state) {
      case AppLifecycleState.resumed:
        // The dialog is gone, and nobody has heard yet how it ended.
        if (_leftWhileAsking) _lock();
      // Only something in front of the app: a call, a dialog of the system.
      case AppLifecycleState.inactive:
        break;
      case AppLifecycleState.hidden:
      case AppLifecycleState.paused:
      case AppLifecycleState.detached:
        if (_asking) {
          _leftWhileAsking = true;
        } else {
          _lock();
        }
    }
  }

  void _lock() {
    if (!_letIn) return;
    setState(() => _letIn = false);
    if (_screen != _Screen.lock) return;
    // Draws the lock now, though nobody can see it, and not only once the app
    // is back with the pages still on the screen.
    SchedulerBinding.instance.scheduleForcedFrame();
  }

  Future<OwnerCheck> _ask(String reason) async {
    if (_asking) return OwnerCheck.closed;
    _asking = true;
    final check = await _system!.confirmOwner(reason: reason);
    _asking = false;
    final left = _leftWhileAsking;
    _leftWhileAsking = false;
    if (!mounted) return check;
    if (check != OwnerCheck.closed) {
      setState(() => _letIn = true);
    } else if (left) {
      _lock();
    }
    return check;
  }

  /// Going back does not close a page that nobody sees: it leaves the app.
  @override
  Future<bool> didPopRoute() async {
    if (_screen == _Screen.pages) return false;
    await SystemNavigator.pop();
    return true;
  }

  @override
  Widget build(BuildContext context) =>
      _LockScope(lock: this, screen: _screen, child: widget.child);
}

class _LockScope extends InheritedWidget {
  const _LockScope({
    required this.lock,
    required this.screen,
    required super.child,
  });

  final _AppLockState lock;
  final _Screen screen;

  @override
  bool updateShouldNotify(_LockScope oldWidget) => screen != oldWidget.screen;
}

/// Covers [child], the navigator with all pages and dialogs, while the user
/// may not see it ([AppLock]). Nothing of it is painted, takes a tap or a
/// key, or is there for screen readers then, and its animations stand still.
class AppLockCover extends StatefulWidget {
  const AppLockCover({super.key, required this.child});

  /// The navigator.
  final Widget child;

  @override
  State<AppLockCover> createState() => _AppLockCoverState();
}

class _AppLockCoverState extends State<AppLockCover> {
  _Screen _screen = _Screen.pages;

  /// Whether the pages have something to go back to.
  bool _canGoBack = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final scope = context.dependOnInheritedWidgetOfExactType<_LockScope>();
    assert(scope != null, 'no AppLock above this widget');
    if (scope!.screen == _screen) return;
    _screen = scope.screen;
    // Newer Androids want to know beforehand who takes the back gesture.
    NavigationNotification(canHandlePop: _screen == _Screen.pages && _canGoBack)
        .dispatch(context);
  }

  bool _onNavigation(NavigationNotification notification) {
    _canGoBack = notification.canHandlePop;
    return _screen != _Screen.pages;
  }

  Future<void> _unlock(String reason) async {
    final check = await AppLock.ask(context, reason: reason);
    if (check != OwnerCheck.noScreenLock || !mounted) return;
    toast(context, SecurityLocalizations.of(context).securityLockUseless);
  }

  @override
  Widget build(BuildContext context) {
    final covered = _screen != _Screen.pages;
    return Stack(
      fit: StackFit.expand,
      children: [
        Offstage(
          offstage: covered,
          child: TickerMode(
            // Not for the first frame: pictures load anew when this changes.
            enabled: _screen != _Screen.lock,
            child: ExcludeFocus(
              excluding: covered,
              child: NotificationListener<NavigationNotification>(
                onNotification: _onNavigation,
                child: widget.child,
              ),
            ),
          ),
        ),
        if (_screen == _Screen.lock) LockedPage(onUnlock: _unlock),
        if (_screen == _Screen.nothing)
          const KeepStartScreen(child: Scaffold()),
      ],
    );
  }
}
