// SPDX-License-Identifier: AGPL-3.0-only

// The app on the real core library and a real server, one of the
// development environment (tools/dev/env.sh up): signs up in three ways, keeps
// a recovery key, goes through the three tabs, looks at the account, checks
// its backup, takes a picture, changes settings, saves what the server has
// about the account, sets up the encryption anew, comes back with a backup
// file, changes phones, with the keys from the server, or with these or
// everything from the phone before, replaces a key, logs out and deletes
// accounts, the same scenarios as on the mock core in test/shell/.
//
// tests/e2e/wp7/ runs it, on this machine with the core library built for it
// and on the Android emulator with the one in the package: the device must
// find the server by its name and trust its certificate.

import 'dart:convert';
import 'dart:io';
import 'dart:ui' show Color;

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/main.dart' show openCore;

import '../test/scenarios/back_up.dart';
import '../test/scenarios/bring_keys_over.dart';
import '../test/scenarios/change_phones.dart';
import '../test/scenarios/change_settings.dart';
import '../test/scenarios/check_backup.dart';
import '../test/scenarios/delete_account.dart';
import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/google_sign_up.dart';
import '../test/scenarios/key_sign_up.dart';
import '../test/scenarios/log_out.dart';
import '../test/scenarios/login_passphrase.dart';
import '../test/scenarios/move_face_to_face.dart';
import '../test/scenarios/replace_key.dart';
import '../test/scenarios/save_own_data.dart';
import '../test/scenarios/see_own_account.dart';
import '../test/scenarios/start_over.dart';
import '../test/scenarios/two_phones.dart';
import '../test/support/core_harness.dart';
import '../test/support/dev_server.dart';
import '../test/support/pictures.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  late UsirApp core;
  // Opens it on this phone, also once more.
  late Future<UsirApp> Function() open;
  setUpAll(() async {
    if (Platform.isAndroid) {
      open = openCore;
    } else {
      await loadHostCore();
      final home = await _newDirectory();
      open = () => _open(home);
    }
    try {
      core = await open();
    } on UsirError catch (error) {
      fail('the core library does not open: ${error.message}');
    }
  });

  testWidgets('signs up with an email address, uses the app and logs out', (
    tester,
  ) async {
    final files = FilesOnPhone(await _newDirectory());
    final address = 'me${DateTime.now().millisecondsSinceEpoch}@example.org';
    var mails = 0;
    Future<String> code() => codeFromMail(address, number: ++mails);
    await emailSignUp(
      tester,
      core,
      server: devServer,
      address: address,
      code: code,
      system: files,
      reopen: () async => core = (await tester.runAsync(open))!,
    );
    await seeOwnAccount(tester);
    const green = Color(0xff3d7a4f);
    files.picture = await plainPicture(tester, green);
    await takePicture(tester, color: green);
    await changeSettings(tester);
    await saveOwnData(tester);
    final own = jsonDecode(files.keptText) as Map<String, Object?>;
    expect(own['user_id'], endsWith(':$devServer'));
    expect(own['profile'], containsPair('name', '小鲍'));
    // It has only a hash of the address.
    expect(own['logins'], [containsPair('kind', 'email')]);
    expect(files.keptText, isNot(contains(address)));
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
        other: (await tester.runAsync(_openAnother))!,
        words: words,
        server: devServer,
        system: files,
      );
    }
    await replaceKey(tester, words: words, server: devServer);
    await deleteKeyIdentity(tester);
  });

  testWidgets('signs up with a Google account, starts over and deletes it', (
    tester,
  ) async {
    final person = 'me${DateTime.now().millisecondsSinceEpoch}';
    LoginInBrowser browser() =>
        LoginInBrowser((page) => linkFromGoogle(page, person: person));
    await googleSignUp(
      tester,
      core,
      browser: browser(),
      server: devServer,
      reopen: () async => core = (await tester.runAsync(open))!,
    );
    final password = await startOver(tester);
    // Left out on the emulator, which takes long enough without it.
    if (!Platform.isAndroid) {
      final phones = TwoPhones(
        tester,
        first: core,
        firstSystem: browser(),
        other: (await tester.runAsync(_openAnother))!,
        otherSystem: browser(),
      );
      await bringKeysOver(
        tester,
        phones,
        password: password,
        server: devServer,
      );
      await moveFaceToFace(tester, phones);
    }
    await deleteGoogleAccount(tester);
  });
}

/// Opens the core library as on a phone of its own.
Future<UsirApp> _openAnother() async => _open(await _newDirectory());

/// Opens the core library on the phone whose files are in [home].
Future<UsirApp> _open(Directory home) => UsirApp.open(
  config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
  host: HostServices(
    dataDir: home.path,
    cacheDir: home.path,
    foreground: true,
    network: NetworkKind.unknown,
  ),
);

/// A directory that goes away with the test.
Future<Directory> _newDirectory() async {
  final dir = await Directory.systemTemp.createTemp('usir-server-test-');
  addTearDown(() => dir.delete(recursive: true));
  return dir;
}
