// SPDX-License-Identifier: AGPL-3.0-only

// The app on the real core library and a real server, one of the
// development environment (tools/dev/env.sh up): signs up in three ways, keeps
// a recovery key, goes through the three tabs, looks at the account, checks
// its backup, changes settings, sets up the encryption anew, comes back with a
// backup file, changes phones, logs out and deletes accounts, the same
// scenarios as in smoke_test.dart.
//
// tests/e2e/wp7/ runs it, on this machine with the core library built for it
// and on the Android emulator with the one in the package: the device must
// find the server by its name and trust its certificate.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/main.dart' show openCore;

import '../test/scenarios/back_up.dart';
import '../test/scenarios/change_phones.dart';
import '../test/scenarios/change_settings.dart';
import '../test/scenarios/check_backup.dart';
import '../test/scenarios/delete_account.dart';
import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/google_sign_up.dart';
import '../test/scenarios/key_sign_up.dart';
import '../test/scenarios/log_out.dart';
import '../test/scenarios/login_passphrase.dart';
import '../test/scenarios/see_own_account.dart';
import '../test/scenarios/start_over.dart';
import '../test/support/core_harness.dart';
import '../test/support/dev_server.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  late UsirApp core;
  setUpAll(() async {
    try {
      core = await (Platform.isAndroid ? openCore() : _openHere());
    } on UsirError catch (error) {
      fail('the core library does not open: ${error.message}');
    }
  });

  testWidgets('signs up with an email address, uses the app and logs out', (
    tester,
  ) async {
    final address = 'me${DateTime.now().millisecondsSinceEpoch}@example.org';
    var mails = 0;
    Future<String> code() => codeFromMail(address, number: ++mails);
    await emailSignUp(
      tester,
      core,
      server: devServer,
      address: address,
      code: code,
    );
    await seeOwnAccount(tester);
    await changeSettings(tester);
    await changeLoginPassphrase(tester, code: code);
    await logOutAndDelete(tester);
  });

  testWidgets('signs up with a key identity and deletes it', (tester) async {
    final files = FilesOnPhone(await _newDirectory());
    final words = await keySignUp(
      tester,
      core,
      server: devServer,
      system: files,
    );
    await seeOwnCode(tester);
    await checkWords(tester, words);
    await backUp(tester);
    await logOutAndDelete(tester);
    await logInWithBackup(tester);
    // The app keeps the key of the account where the phone has only one place
    // for it. A computer has one for each app.
    if (!Platform.isAndroid) {
      await changePhones(
        tester,
        core: core,
        other: (await tester.runAsync(_open))!,
        words: words,
        server: devServer,
      );
    }
    await deleteKeyIdentity(tester);
  });

  testWidgets('signs up with a Google account, starts over and deletes it', (
    tester,
  ) async {
    final person = 'me${DateTime.now().millisecondsSinceEpoch}';
    await googleSignUp(
      tester,
      core,
      browser: LoginInBrowser((page) => linkFromGoogle(page, person: person)),
      server: devServer,
    );
    await startOver(tester);
    await deleteGoogleAccount(tester);
  });
}

/// Loads the core library built for this machine and opens it.
Future<UsirApp> _openHere() async {
  await loadHostCore();
  return _open();
}

/// Opens the core library on a directory of its own, as on a phone of its own.
Future<UsirApp> _open() async {
  final dir = await _newDirectory();
  return UsirApp.open(
    config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
    host: HostServices(
      dataDir: dir.path,
      cacheDir: dir.path,
      foreground: true,
      network: NetworkKind.unknown,
    ),
  );
}

/// A directory that goes away with the test.
Future<Directory> _newDirectory() async {
  final dir = await Directory.systemTemp.createTemp('usir-server-test-');
  addTearDown(() => dir.delete(recursive: true));
  return dir;
}
