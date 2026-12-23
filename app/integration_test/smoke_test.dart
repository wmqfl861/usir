// SPDX-License-Identifier: AGPL-3.0-only

// The smoke test of an app build on the Android emulator and the iOS
// simulator: on the mock core, sign up in two ways and go through the three
// tabs, the same scenarios as in test/.
//
//   flutter test integration_test/smoke_test.dart -d <device>

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/key_sign_up.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(installThrowingCore);

  testWidgets('signs up and goes through the three tabs', (tester) async {
    await emailSignUp(
      tester,
      MockUsirApp(),
      address: 'me@example.org',
      code: () async => MockCodeCheck.code,
    );
  });

  testWidgets('signs up with a key identity', (tester) async {
    await keySignUp(tester, MockUsirApp());
  });
}
