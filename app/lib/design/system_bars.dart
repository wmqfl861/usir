// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Lets the page go up to the edges of the screen, behind the clock at the
/// top and the phone's buttons at the bottom, as phones do by themselves
/// from Android 15 on. Without this, Android 10 to 14 have a black strip
/// under a light page. Called once, before the first frame.
///
/// Android 9 and earlier have no such mode: there the page ends above the
/// buttons, and [SystemBars] gives their strip the colour of the page.
void useWholeScreen() {
  if (defaultTargetPlatform == TargetPlatform.android) {
    SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
  }
}

/// Makes the clock and the phone's buttons, which are on top of the page,
/// dark on a light page and light on a dark one: Android has them white if
/// nobody says otherwise. The theme around this decides, so a page that is
/// dark in both themes needs one of its own.
class SystemBars extends StatelessWidget {
  const SystemBars({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final page = theme.brightness;
    final ink = switch (page) {
      Brightness.light => Brightness.dark,
      Brightness.dark => Brightness.light,
    };
    final isBehindButtons = MediaQuery.viewPaddingOf(context).bottom > 0;
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: SystemUiOverlayStyle(
        // For the iPhone, which chooses the colour of the clock.
        statusBarBrightness: page,
        statusBarColor: Colors.transparent,
        statusBarIconBrightness: ink,
        // Android puts a veil under the three buttons by itself, so that
        // they can be seen above a list.
        systemNavigationBarColor: isBehindButtons
            ? Colors.transparent
            : theme.scaffoldBackgroundColor,
        systemNavigationBarIconBrightness: ink,
      ),
      child: child,
    );
  }
}
