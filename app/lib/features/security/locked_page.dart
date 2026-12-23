// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'l10n/security_localizations.dart';

/// What the app shows in place of its pages while it is locked. It asks the
/// user to unlock on its own when it comes up, and again each time the app
/// comes back from the background; for when they closed the dialog there is
/// a button.
class LockedPage extends StatefulWidget {
  const LockedPage({super.key, required this.onUnlock});

  /// Has the user unlock, for the reason given; done when they have or have
  /// not.
  final Future<void> Function(String reason) onUnlock;

  @override
  State<LockedPage> createState() => _LockedPageState();
}

class _LockedPageState extends State<LockedPage> {
  late final AppLifecycleListener _lifecycle;

  /// Whether to ask as soon as the app is in front.
  bool _asksByItself = true;
  bool _asking = false;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(
      // The dialog itself takes the app to the background on some phones, and
      // asking again after that would never end.
      onHide: () => _asksByItself |= !_asking,
      onResume: _askOnce,
    );
    final state = WidgetsBinding.instance.lifecycleState;
    if (state == null || state == AppLifecycleState.resumed) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _askOnce());
    }
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  void _askOnce() {
    if (!mounted || !_asksByItself) return;
    _asksByItself = false;
    _ask();
  }

  Future<void> _ask() async {
    if (_asking) return;
    _asking = true;
    await widget.onUnlock(
      SecurityLocalizations.of(context).securityUnlockReason,
    );
    _asking = false;
  }

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    // It is no route, but screen readers say that it is there as if it were.
    return Semantics(
      scopesRoute: true,
      namesRoute: true,
      explicitChildNodes: true,
      label: texts.securityLockedTitle,
      // What the pages below tell the user for a moment does not show up
      // here.
      child: ScaffoldMessenger(
        child: Scaffold(
          // Without a title; it sees to the colours of the status bar.
          appBar: AppBar(),
          body: SafeArea(
            top: false,
            child: PagePlaceholder(
              icon: Icons.lock_outline,
              tone: Tone.info,
              title: texts.securityLockedTitle,
              text: texts.securityLockedText,
              action: UsirButton(
                key: const Key('locked.unlock'),
                label: texts.securityUnlock,
                expand: false,
                onPressed: _ask,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
