// SPDX-License-Identifier: AGPL-3.0-only

// The self-check of an app build (G0 item 6), on the Android emulator and the
// iOS simulator: the packaged core library opens an SQLCipher archive and the
// SDK's stores in the app's data directory and creates a WebRTC offer.
//
//   flutter test integration_test/selfcheck_test.dart -d <device>

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path_provider/path_provider.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/selfcheck.dart';
import 'package:usir_app/core_api/library.dart';
import 'package:usir_app/main.dart' show openCore;

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(loadCoreLibrary);

  test('the core library passes its self-check', () async {
    final dir = await getApplicationSupportDirectory();
    await dir.create(recursive: true);
    final report = await runSelfcheck(dir: dir.path);

    // One line the CI job picks out of the log.
    // ignore: avoid_print
    print(
      'USIR_SELFCHECK ${jsonEncode({'platform': Platform.operatingSystem, 'core_version': report.coreVersion, 'sqlcipher_version': report.sqlcipherVersion, 'sqlcipher_provider': report.sqlcipherProvider, 'webrtc_offer_len': report.webrtcOfferLen.toInt(), 'sqlcipher_ms': report.sqlcipherMs.toInt(), 'matrix_ms': report.matrixMs.toInt(), 'webrtc_ms': report.webrtcMs.toInt()})}',
    );

    expect(report.sqlcipherVersion, startsWith('4.'));
    expect(
      report.sqlcipherProvider,
      Platform.isIOS ? 'commoncrypto' : 'openssl',
    );
    expect(report.matrixDeviceKey, isNotEmpty);
    expect(report.webrtcOfferLen.toInt(), greaterThan(0));
    expect(Directory('${dir.path}/usir-selfcheck').existsSync(), isFalse);
  });

  test('the app opens the core library the way it starts', () async {
    final core = await openCore();
    expect(core.coreVersion(), isNotEmpty);
    expect(
      await core.sessionState().first,
      const SessionState(phase: SessionPhase.signedOut),
    );
    core.dispose();
  });
}
