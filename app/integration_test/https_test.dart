// SPDX-License-Identifier: AGPL-3.0-only

// HTTPS from the packaged core library, on the Android emulator: the system
// checks the certificates of the servers (docs/adr/0016). The servers and
// their certificate authorities come from tests/e2e/wp9/android_https.sh,
// which also runs this test.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path_provider/path_provider.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/selfcheck.dart';
import 'package:usir_app/core_api/library.dart';

/// The machine the emulator runs on.
const _host = '10.0.2.2';

// The ports of tests/e2e/wp9/https_servers.py.
const _good = 18440;
const _userCaOnly = 18444;
const _refused = {
  (18441, 'for another name'): 'certificate not valid for name "$_host"',
  (18442, 'that has expired'): 'invalid peer certificate: Expired',
  (18443, 'that signs itself'): 'invalid peer certificate: UnknownIssuer',
  (_userCaOnly, 'from an authority that only the user has installed'):
      'invalid peer certificate: UnknownIssuer',
  (18445, 'whose intermediate is missing'):
      'invalid peer certificate: UnknownIssuer',
  (18446, 'for clients only'):
      'invalid peer certificate: Other(OtherError(EkuError))',
};

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  late String dir;
  setUpAll(() async {
    await loadCoreLibrary();
    final data = await getApplicationSupportDirectory();
    await data.create(recursive: true);
    dir = data.path;
  });

  Future<SelfcheckReport> ask(int port) =>
      runSelfcheck(dir: dir, server: 'https://$_host:$port');

  test('a request goes through when the system trusts the server', () async {
    expect((await ask(_good)).serverMs, isNotNull);
  });

  test('the app can read the authority that the user has installed', () async {
    // It vouches for the server, so that what refuses the server below is
    // that the app does not trust such authorities.
    final context = SecurityContext();
    for (final file in Directory(
      '/data/misc/user/0/cacerts-added',
    ).listSync().whereType<File>()) {
      context.setTrustedCertificatesBytes(file.readAsBytesSync());
    }
    final socket = await SecureSocket.connect(
      _host,
      _userCaOnly,
      context: context,
    );
    await socket.close();
  });

  for (final MapEntry(key: (port, name), value: reason) in _refused.entries) {
    test('no request goes to a server with a certificate $name', () async {
      await expectLater(
        ask(port),
        throwsA(
          isA<UsirError>()
              .having((e) => e.kind, 'kind', ErrorKind.network)
              .having((e) => e.message, 'message', contains(reason)),
        ),
      );
    });
  }

  test('the good server still gets requests after the bad ones', () async {
    expect((await ask(_good)).serverMs, isNotNull);
  });

  test('EXPERIMENT real servers', () async {
    for (final server in [
      'https://valid-isrgrootx1.letsencrypt.org',
      'https://valid-isrgrootx2.letsencrypt.org',
      'https://letsencrypt.org',
      'https://matrix.org',
      'https://www.google.com',
    ]) {
      String result;
      try {
        result = 'ok, ${(await runSelfcheck(dir: dir, server: server)).serverMs} ms';
      } on UsirError catch (e) {
        result = e.message;
      }
      // ignore: avoid_print
      print('USIR_SELFCHECK $server: $result');
    }
  });
}
