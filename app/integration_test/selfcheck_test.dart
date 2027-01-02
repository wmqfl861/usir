// SPDX-License-Identifier: AGPL-3.0-only

// The self-check of an app build (G0 item 6), on the Android emulator and the
// iOS simulator: the packaged core library opens an SQLCipher archive and the
// SDK's stores in the app's data directory, creates a WebRTC offer and keeps
// a secret in the phone's secret store for a moment.
//
//   flutter test integration_test/selfcheck_test.dart -d <device>

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/selfcheck.dart';
import 'package:usir_app/core_api/library.dart';
import 'package:usir_app/main.dart' show openCore;
import 'package:usir_app/platform/data_directory.dart';

/// The keychain of an iPhone simulator that has just started has taken half a
/// minute to keep a secret.
const _limit = Timeout(Duration(minutes: 3));

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(loadCoreLibrary);

  test('the core library passes its self-check', () async {
    final dir = await coreDataDirectory();
    final report = await runSelfcheck(dir: dir);

    // One line the CI job picks out of the log.
    // ignore: avoid_print
    print(
      'USIR_SELFCHECK ${jsonEncode({'platform': Platform.operatingSystem, 'core_version': report.coreVersion, 'sqlcipher_version': report.sqlcipherVersion, 'sqlcipher_provider': report.sqlcipherProvider, 'webrtc_offer_len': report.webrtcOfferLen.toInt(), 'sqlcipher_ms': report.sqlcipherMs.toInt(), 'matrix_ms': report.matrixMs.toInt(), 'webrtc_ms': report.webrtcMs.toInt(), 'secrets_ms': report.secretsMs?.toInt()})}',
    );

    expect(report.sqlcipherVersion, startsWith('4.'));
    expect(
      report.sqlcipherProvider,
      Platform.isIOS ? 'commoncrypto' : 'openssl',
    );
    expect(report.matrixDeviceKey, isNotEmpty);
    expect(report.webrtcOfferLen.toInt(), greaterThan(0));
    expect(report.secretsMs, isNotNull);
    expect(Directory('$dir/usir-selfcheck').existsSync(), isFalse);
  }, timeout: _limit);

  test('the app opens the core library the way it starts', () async {
    final core = await openCore();
    expect(core.coreVersion(), isNotEmpty);
    expect(
      await core.sessionState().first,
      const SessionState(phase: SessionPhase.signedOut),
    );
    // Stays open, as in the app: from now on it hears of every change of the
    // network.
  }, timeout: _limit);
}
