// SPDX-License-Identifier: AGPL-3.0-only

// From the first page to a new account with a key identity.

@TestOn('linux')
library;

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/login_draft.dart';
import 'package:usir_app/features/keys/key_backup_page.dart';
import 'package:usir_app/features/keys/key_page.dart';
import 'package:usir_app/features/keys/key_quiz_page.dart';
import 'package:usir_app/features/keys/key_register_page.dart';
import 'package:usir_app/features/keys/key_risks_page.dart';
import 'package:usir_app/features/keys/key_words_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart';
import 'pages.dart';

LoginDraft _draft({MockServer? server, String inviteCode = ''}) => LoginDraft(
  server: (server ?? MockServer()).info.value,
  inviteCode: TextEditingController(text: inviteCode),
  onLoggedIn: (_) {},
);

void main() {
  setUpGoldens();

  pageGolden(
    'key',
    core: newPhone,
    page: () => KeyPage(draft: _draft()),
  );

  pageGolden(
    'key_invite',
    core: newPhone,
    page: () => KeyPage(
      draft: _draft(
        server: MockServer(name: own, inviteCodes: {'demo'}),
      ),
    ),
  );

  pageGolden(
    'key_no_new',
    core: newPhone,
    page: () => KeyPage(
      draft: _draft(
        server: MockServer(signUpMethods: const [LoginMethod.email]),
      ),
    ),
  );

  pageGolden(
    'key_risks',
    core: newPhone,
    page: () => KeyRisksPage(draft: _draft()),
    act: (tester) => tapOn(tester, key('keys.risk.0')),
  );

  pageGolden(
    'key_backup',
    page: () => KeyBackupPage(setup: setupOf(MnemonicLanguage.english)),
  );

  pageGolden(
    'key_words',
    page: () =>
        KeyWordsPage(setup: setupOf(MnemonicLanguage.chineseSimplified)),
  );

  pageGolden(
    'key_words_wrong',
    page: () => KeyWordsPage(setup: setupOf(MnemonicLanguage.english)),
    act: (tester) async {
      await tapOn(tester, key('keys.written'));
      for (var i = 0; i < 3; i++) {
        await typeInto(tester, key('keys.word.$i'), 'able');
      }
      await tapOn(tester, key('keys.check'));
    },
  );

  pageGolden(
    'key_quiz',
    page: () => KeyQuizPage(setup: setupOf(MnemonicLanguage.english)),
    act: (tester) => typeInto(tester, key('keys.word.0'), 'candy'),
  );

  pageGolden(
    'key_register',
    core: newPhone,
    page: () => KeyRegisterPage(draft: _draft()),
  );

  testWidgets('shows the words as large as the phone asks for', (tester) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = Size(phone.width, 3000);
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    double left(int place) => tester.getTopLeft(key('keys.place.$place')).dx;

    for (final (factor, columns) in [(1.0, 2), (1.3, 2), (1.5, 1), (2.0, 1)]) {
      tester.platformDispatcher.textScaleFactorTestValue = factor;
      await pumpPage(
        tester,
        newPhone(),
        KeyWordsPage(
          key: ValueKey(factor),
          setup: setupOf(MnemonicLanguage.english),
        ),
      );
      expect({
        for (var place = 1; place <= 12; place++) left(place),
      }, hasLength(columns));
      for (var place = 1; place <= 12; place++) {
        final word = tester.renderObject<RenderParagraph>(
          find.descendant(
            of: key('keys.place.$place'),
            matching: find.byType(RichText),
          ),
        );
        expect(word.textScaler.scale(16), 16 * factor, reason: '$place');
      }
    }
  });

  testWidgets('signs up after the risks and the check of the backup', (
    tester,
  ) async {
    final core = newPhone();
    final system = FakeSystem();
    await startApp(tester, core, system: system);
    await tapOn(tester, key('welcome.key'));
    await tapOn(tester, key('keys.new'));

    // Every risk has to be ticked.
    for (var risk = 0; risk < 3; risk++) {
      expect(canTap(tester, key('keys.create')), isFalse);
      await tapOn(tester, key('keys.risk.$risk'));
    }
    await tapOn(tester, key('keys.risk.1'));
    expect(canTap(tester, key('keys.create')), isFalse);
    await tapOn(tester, key('keys.risk.1'));
    expect(system.screenHidden, isFalse);
    await tapOn(tester, key('keys.create'));

    // Without a backup there is no way on, and nothing is registered.
    expect(find.byType(KeyBackupPage), findsOneWidget);
    await tapOn(tester, key('keys.words'));
    expect(system.screenHidden, isTrue);
    for (final (index, word) in (await waitingKey(core).words()).indexed) {
      final shown = tester.widget<WholeText>(key('keys.place.${index + 1}'));
      expect(shown.text, word);
    }
    // In the language of the app.
    expect(waitingKey(core).language, MnemonicLanguage.chineseSimplified);

    await tapOn(tester, key('keys.written'));
    expect(canTap(tester, key('keys.check')), isFalse);
    expect(system.screenHidden, isTrue);
    await goBack(tester);
    await answerQuiz(tester, core);
    expect(find.byType(KeyRegisterPage), findsOneWidget);
    expect(system.screenHidden, isFalse);
    expect(core.session.value.phase, SessionPhase.signedOut);

    final userId = waitingKey(core).userId();
    await tapOn(tester, key('keys.register'));
    expect(core.session.value.userId, userId);
    expect(find.byType(HomeTabs), findsOneWidget);
    expect(find.byType(KeyRegisterPage), findsNothing);
  });

  testWidgets('shows the words again after a wrong one', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    await makeKey(tester);
    await tapOn(tester, key('keys.words'));
    final before = waitingKey(core).quizPositions;
    expect(find.textContaining('刚才有词对不上'), findsNothing);
    await answerQuiz(tester, core, words: ['山', '山', '山']);
    expect(find.byType(KeyWordsPage), findsOneWidget);
    expect(find.byType(KeyQuizPage), findsNothing);
    expect(find.textContaining('刚才有词对不上'), findsOneWidget);
    expect(waitingKey(core).isBackedUp, isFalse);

    // Other words than before are asked for.
    final now = waitingKey(core).quizPositions;
    expect(now, isNot(before));
    await tapOn(tester, key('keys.written'));
    for (final place in now) {
      expect(find.text('第 $place 个词'), findsOneWidget);
    }
    await goBack(tester);
    await answerQuiz(tester, core);
    expect(find.byType(KeyRegisterPage), findsOneWidget);
  });

  testWidgets('another language makes another key', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    await makeKey(tester);
    await tapOn(tester, key('keys.words'));
    final first = waitingKey(core);

    await tapOn(tester, key('keys.language'));
    await tapOn(tester, find.text('取消'));
    expect(waitingKey(core), same(first));

    await tapOn(tester, key('keys.language'));
    await tapOn(tester, key('dialog.confirm'));
    final second = waitingKey(core);
    expect(second, isNot(same(first)));
    expect(second.language, MnemonicLanguage.english);
    final word = tester.widget<WholeText>(key('keys.place.1')).text;
    expect(word, (await second.words()).first);
    expect(find.text('换成中文词'), findsOneWidget);

    await answerQuiz(tester, core);
    expect(find.byType(KeyRegisterPage), findsOneWidget);
  });

  testWidgets('no words are shown when another key could not be made', (
    tester,
  ) async {
    final core = newPhone();
    await startApp(tester, core);
    await makeKey(tester);
    await tapOn(tester, key('keys.words'));

    await tapOn(tester, key('keys.language'));
    core.authApi.storedKeyError = MockSecurityErrors.keyIdentityNewer;
    await tapOn(tester, key('dialog.confirm'));
    expect(key('keys.place.1'), findsNothing);
    expect(key('keys.written'), findsNothing);
    expect(find.textContaining('请先更新 App'), findsOneWidget);

    core.authApi.storedKeyError = null;
    await tapOn(tester, key('keys.retry'));
    expect(key('keys.place.1'), findsOneWidget);
    expect(waitingKey(core).language, MnemonicLanguage.english);
  });

  testWidgets('goes on after an error of the server', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    await makeKey(tester);
    await tapOn(tester, key('keys.words'));
    await answerQuiz(tester, core);

    core.phone.serverError = MockErrors.offline;
    await tapOn(tester, key('keys.register'));
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    core.phone.serverError = null;
    await tapOn(tester, key('keys.register'));
    expect(core.session.value.phase, SessionPhase.signedIn);
  });

  testWidgets('asks for the invite code before the key is made', (
    tester,
  ) async {
    final core = newPhone(
      servers: [
        MockServer(inviteCodes: {'demo'}),
      ],
    );
    await startApp(tester, core);
    await tapOn(tester, key('welcome.key'));
    expect(canTap(tester, key('keys.new')), isFalse);
    // Whoever has an account needs none.
    expect(canTap(tester, key('keys.logIn')), isTrue);
    await typeInto(tester, key('login.inviteCode'), 'wrong');
    await tapOn(tester, key('keys.new'));
    for (var risk = 0; risk < 3; risk++) {
      await tapOn(tester, key('keys.risk.$risk'));
    }
    await tapOn(tester, key('keys.create'));
    await tapOn(tester, key('keys.words'));
    await answerQuiz(tester, core);

    // It is corrected on the last page: the key stays.
    await tapOn(tester, key('keys.register'));
    expect(find.textContaining('这个邀请码用不了'), findsOneWidget);
    await typeInto(tester, key('login.inviteCode'), 'demo');
    expect(find.textContaining('这个邀请码用不了'), findsNothing);
    await tapOn(tester, key('keys.register'));
    expect(core.session.value.phase, SessionPhase.signedIn);
  });

  testWidgets('a server that takes no new key identities', (tester) async {
    final core = newPhone(
      servers: [
        MockServer(signUpMethods: const [LoginMethod.email]),
      ],
    );
    await startApp(tester, core);
    await tapOn(tester, key('welcome.key'));
    expect(key('keys.new'), findsNothing);
    expect(canTap(tester, key('keys.logIn')), isTrue);
  });
}
