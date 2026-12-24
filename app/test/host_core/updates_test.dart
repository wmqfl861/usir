// SPDX-License-Identifier: AGPL-3.0-only

// The core library built for this machine (`cargo build -p usir-ffi` in core/
// first) is that of an app that a store updates: it has no updates.
@Tags(['host-core'])
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/updates.dart';

import '../support/core_harness.dart';

void main() {
  setUpAll(loadHostCore);

  test('there are no updates', () async {
    final dir = await Directory.systemTemp.createTemp('usir-host-core-');
    addTearDown(() => dir.delete(recursive: true));
    final core = await UsirApp.open(
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh-Hans'),
      host: HostServices(
        dataDir: dir.path,
        cacheDir: dir.path,
        network: NetworkKind.unknown,
        foreground: true,
      ),
    );
    addTearDown(core.dispose);
    final installed = InstalledApp(versionCode: BigInt.one, sdk: 24);
    await expectLater(
      core.updates(installed: installed),
      throwsA(
        isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.unsupported),
      ),
    );
  });
}
