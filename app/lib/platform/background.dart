// SPDX-License-Identifier: AGPL-3.0-only

// What the system asks of an app that has left the screen. Only iOS does; the
// native half is BackgroundChannel.swift.

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../core_api/generated/api/app.dart';

const _channel = MethodChannel('org.usir.app/background');

/// Has [core] rest each time before the system suspends the app.
void restBeforeSuspension(UsirApp core) =>
    _channel.setMethodCallHandler((call) async {
      // Who left while the core library was being opened may be back by now:
      // the call has waited for this handler, and nothing would say again that
      // the app is in the foreground.
      if (WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
        return;
      }
      // First of all, and not from within the call after it: by the time that
      // one gets going the user may be back.
      core.setForeground(foreground: false);
      await core.restInBackground();
    });
