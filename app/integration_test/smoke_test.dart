// SPDX-License-Identifier: AGPL-3.0-only

// The smoke test of an app build on the Android emulator and the iOS
// simulator: on the mock core, sign up in three ways, keep a recovery key, go
// through the three tabs, look at the account, change settings, set up the
// encryption anew, change phones, replace a key, log out and delete accounts,
// the same scenarios as in test/.
//
//   flutter test integration_test/smoke_test.dart -d <device>

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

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
import '../test/scenarios/replace_key.dart';
import '../test/scenarios/see_own_account.dart';
import '../test/scenarios/start_over.dart';
import '../test/support/fake_system.dart';
import '../test/support/mock_browser.dart';
import '../test/support/second_phone.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(installThrowingCore);

  testWidgets('a try that fails', (tester) async {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(seconds: 20)),
    );
    fail('as intended');
  });

  testWidgets('signs up, uses the app and logs out', (tester) async {
    Future<String> code() async => MockCodeCheck.code;
    await emailSignUp(
      tester,
      MockUsirApp(),
      address: 'me@example.org',
      code: code,
    );
    await seeOwnAccount(tester);
    await changeSettings(tester);
    await changeLoginPassphrase(tester, code: code);
    await logOutAndDelete(tester);
  });

  testWidgets('signs up with a key identity and deletes it', (tester) async {
    final core = MockUsirApp();
    final system = FakeSystem(core);
    final words = await keySignUp(tester, core, system: system);
    await seeOwnCode(tester);
    await checkWords(tester, words);
    await backUp(tester);
    await logOutAndDelete(tester);
    await logInWithBackup(tester);
    await changePhones(
      tester,
      core: core,
      other: secondPhone(core),
      words: words,
      system: system,
    );
    await replaceKey(tester, words: words);
    await deleteKeyIdentity(tester);
  });

  testWidgets('signs up with a Google account, starts over and deletes it', (
    tester,
  ) async {
    final core = MockUsirApp();
    await googleSignUp(tester, core, browser: mockBrowser(core));
    await startOver(tester);
    await deleteGoogleAccount(tester);
  });
}
