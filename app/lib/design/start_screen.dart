// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

/// Stands around a page that has nothing to show yet. When the app starts
/// with it, the phone goes on showing its own start screen, with the icon of
/// the app, until something else is there: an empty page in between would
/// only flash.
class KeepStartScreen extends StatefulWidget {
  const KeepStartScreen({super.key, required this.child});

  /// How long the start screen stays at most. When it takes longer to start,
  /// the user should see that the app is at it.
  static const limit = Duration(seconds: 2);

  /// The page.
  final Widget child;

  @override
  State<KeepStartScreen> createState() => _KeepStartScreenState();
}

class _KeepStartScreenState extends State<KeepStartScreen> {
  /// Runs for as long as this keeps the start screen.
  late final Timer _limit;

  @override
  void initState() {
    super.initState();
    // Of no effect once the app has shown anything.
    WidgetsBinding.instance.deferFirstFrame();
    _limit = Timer(KeepStartScreen.limit, _letGo);
  }

  void _letGo() => WidgetsBinding.instance.allowFirstFrame();

  @override
  void dispose() {
    if (_limit.isActive) {
      _limit.cancel();
      // The frame that has the next page in it was not shown. Once it is
      // over, this shows it.
      scheduleMicrotask(_letGo);
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
