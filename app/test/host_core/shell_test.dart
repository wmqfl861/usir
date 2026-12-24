// SPDX-License-Identifier: AGPL-3.0-only

// The same scenario as in test/shell/, against the core library built for
// this machine: `cargo build -p usir-ffi` in core/ first.
@Tags(['host-core'])
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';

import '../scenarios/first_start.dart';
import '../support/core_harness.dart';

void main() {
  setUpAll(loadHostCore);

  testWidgets('starts without an account', (tester) async {
    final core = (await tester.runAsync(() async {
      final dir = await Directory.systemTemp.createTemp('usir-host-core-');
      addTearDown(() => dir.delete(recursive: true));
      return UsirApp.open(
        config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
        host: HostServices(
          dataDir: dir.path,
          cacheDir: dir.path,
          foreground: true,
          network: NetworkKind.unknown,
        ),
      );
    }))!;
    addTearDown(core.dispose);
    expect(core.coreVersion(), isNot('mock'));
    // The app is in front, so there is nothing to wait for.
    await tester.runAsync(core.restInBackground);
    await firstStart(tester, core);
  });
}
