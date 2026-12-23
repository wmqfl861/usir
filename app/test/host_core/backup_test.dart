// SPDX-License-Identifier: AGPL-3.0-only

// BackupApi against the core library built for this machine (`cargo build
// -p usir-ffi` in core/ first). Only opening a file is implemented, which
// security_test.dart does with a key file; the other functions say that they
// are not, and the streams of their tasks cannot be reached before that.
@Tags(['host-core'])
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';

import '../support/core_harness.dart';

final _throwsUnsupported = throwsA(
  isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.unsupported),
);

void main() {
  setUpAll(loadHostCore);

  test('the functions fail as the caller can catch', () async {
    final dir = await Directory.systemTemp.createTemp('usir-host-core-');
    addTearDown(() => dir.delete(recursive: true));
    final core = await UsirApp.open(
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
      host: HostServices(
        dataDir: dir.path,
        cacheDir: dir.path,
        foreground: true,
        network: NetworkKind.unknown,
      ),
    );
    addTearDown(core.dispose);

    final backup = core.backup();
    final path = '${dir.path}/backup';
    const password = 'correct horse battery';
    await expectLater(
      backup.exportBackup(path: path, password: password),
      _throwsUnsupported,
    );
    await expectLater(
      backup.openBackup(path: path, password: password),
      throwsA(
        isA<UsirError>()
            .having((e) => e.kind, 'kind', ErrorKind.notFound)
            .having((e) => e.code, 'code', 'USIR_CLIENT_NOT_FOUND'),
      ),
    );
    await expectLater(backup.receiveFromOldPhone(), _throwsUnsupported);
    await expectLater(
      backup.sendToNewPhone(link: 'usir://m#'),
      _throwsUnsupported,
    );
    await expectLater(backup.restoreFromServer(), _throwsUnsupported);
    await expectLater(backup.exportContacts(path: path), _throwsUnsupported);
    expect(File(path).existsSync(), isFalse);
  });
}
