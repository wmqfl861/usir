// SPDX-License-Identifier: AGPL-3.0-only

// What the system asks of an app that has left the screen. Only iOS does; the
// native half is BackgroundChannel.swift.

import 'package:flutter/services.dart';

import '../core_api/generated/api/app.dart';

const _channel = MethodChannel('org.usir.app/background');

/// Has [core] rest each time before the system suspends the app.
void restBeforeSuspension(UsirApp core) =>
    _channel.setMethodCallHandler((call) async {
      // First of all, and not from within the call after it: by the time that
      // one gets going the user may be back.
      core.setForeground(foreground: false);
      await core.restInBackground();
    });
