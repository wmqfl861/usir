// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages for key identities share.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/keys/key_setup.dart';

import '../../support/taps.dart';
import '../account/pages.dart';

/// From the first page to the backup of a new key.
Future<void> makeKey(WidgetTester tester) async {
  await tapOn(tester, key('welcome.key'));
  await tapOn(tester, key('keys.new'));
  for (var risk = 0; risk < 3; risk++) {
    await tapOn(tester, key('keys.risk.$risk'));
  }
  await tapOn(tester, key('keys.create'));
}

/// The key that waits on the phone of [core].
MockNewKey waitingKey(MockUsirApp core) => core.authApi.unregistered!;

/// From the 12 words to the end of the check, with [words] as the answer;
/// the right one by default.
Future<void> answerQuiz(
  WidgetTester tester,
  MockUsirApp core, {
  List<String>? words,
}) async {
  await tapOn(tester, key('keys.written'));
  final answer = words ?? waitingKey(core).quizAnswer;
  for (final (index, word) in answer.indexed) {
    await typeInto(tester, key('keys.word.$index'), word);
  }
  await tapOn(tester, key('keys.check'));
}

/// The pages of a new key on [phone] without what comes before them, for
/// pictures.
KeySetup setupOf(MnemonicLanguage language, {MockPhone? phone}) => KeySetup(
  key: MockNewKey(
    phone: phone ?? MockPhone(),
    userId: MockPhone.accountOf(3, official),
    key: 3,
    language: language,
  ),
  makeAnother: (language) => Future<NewKey>.error(StateError('not here')),
  onBackedUp: (_) {},
);
