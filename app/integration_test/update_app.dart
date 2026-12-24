// SPDX-License-Identifier: AGPL-3.0-only

// An app that does nothing but bring its own update, for
// tests/e2e/wp9/android_update.sh: the app's own AppUpdates, with the core
// library of the package. It says in the phone's log what becomes of it.

import 'package:flutter/widgets.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/main.dart' show openCore;
import 'package:usir_app/platform/updates.dart';

void _say(String what) => debugPrint('USIR_UPDATE $what');

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const ColoredBox(color: Color(0xFF1565C0)));
  try {
    final updates = await AppUpdates.start(await openCore());
    final newest = await updates.look();
    _say('newest ${newest?.versionName}');
    if (newest == null) return;
    // It answers false until the app is in front.
    while (!await updates.update()) {
      await Future<void>.delayed(const Duration(seconds: 1));
    }
    _say('handed on');
  } on UsirError catch (e) {
    _say('error ${e.code}');
  }
}
