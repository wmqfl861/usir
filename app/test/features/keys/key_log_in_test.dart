// SPDX-License-Identifier: AGPL-3.0-only

// Logging in to a key identity with its 12 words.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/login_draft.dart';
import 'package:usir_app/features/keys/key_file_log_in_page.dart';
import 'package:usir_app/features/keys/key_log_in_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart';

/// The key of the account in these tests, and one it had before.
const _key = 5;
const _oldKey = 2;
final _account = MockPhone.accountOf(_key, official);

MockUsirApp _core({bool inUseElsewhere = false}) {
  final core = newPhone();
  core.phone.serverKeys[_account] = [_oldKey, _key];
  if (inUseElsewhere) core.phone.inUseElsewhere.add(_account);
  return core;
}

KeyLogInPage _page() => KeyLogInPage(
  draft: LoginDraft(
    server: MockServer().info.value,
    inviteCode: TextEditingController(),
    onLoggedIn: (_) {},
  ),
);

Future<void> _open(WidgetTester tester, MockUsirApp core) async {
  await startApp(tester, core);
  await tapOn(tester, key('welcome.key'));
  await tapOn(tester, key('keys.logIn'));
}

Finder get _field =>
    find.descendant(of: key('keys.mnemonic'), matching: find.byType(TextField));

String _typed(WidgetTester tester) =>
    tester.widget<TextField>(_field).controller!.text;

Future<void> _type(WidgetTester tester, String text) =>
    typeInto(tester, _field, text);

bool _canLogIn(WidgetTester tester) =>
    canTap(tester, key('keys.logInWithWords'));

void main() {
  setUpGoldens();

  pageGolden('log_in', core: _core, page: _page);

  pageGolden(
    'log_in_typing',
    core: _core,
    page: _page,
    act: (tester) => _type(tester, 'forest garden ca'),
  );

  pageGolden(
    'log_in_wrong',
    core: _core,
    page: _page,
    act: (tester) => _type(tester, 'forest gardn hockey'),
  );

  pageGolden(
    'log_in_unknown',
    core: _core,
    page: _page,
    act: (tester) async {
      await _type(tester, MockMnemonics.text(9));
      await tapOn(tester, key('keys.logInWithWords'));
    },
  );

  pageGolden(
    'log_in_no_record',
    core: () =>
        _core()..phone.serverError = MockKeyIdentityErrors.historyMissing,
    page: _page,
    act: (tester) async {
      await _type(tester, MockMnemonics.text(_key));
      await tapOn(tester, key('keys.logInWithWords'));
    },
  );

  testWidgets('logs in with the words', (tester) async {
    final core = _core();
    final system = FakeSystem();
    await startApp(tester, core, system: system);
    await tapOn(tester, key('welcome.key'));
    await tapOn(tester, key('keys.logIn'));
    expect(system.screenHidden, isTrue);
    expect(_canLogIn(tester), isFalse);
    await _type(tester, MockMnemonics.text(_key));
    await tapOn(tester, key('keys.logInWithWords'));
    expect(core.session.value.phase, SessionPhase.signedIn);
    expect(core.session.value.userId, _account);
    expect(system.screenHidden, isFalse);
    // Its messages come next.
    expect(find.byType(BringOverPage), findsOneWidget);
    await tapOn(tester, key('moving.start'));
    await tapOn(tester, key('dialog.confirm'));
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('reads Chinese words without spaces', (tester) async {
    final core = _core();
    await _open(tester, core);
    final words = MockMnemonics.words(
      _key,
      language: MnemonicLanguage.chineseSimplified,
    ).join();
    await _type(tester, words.substring(0, 11));
    expect(find.text('已输入 11 个，共 12 个'), findsOneWidget);
    expect(_canLogIn(tester), isFalse);
    await _type(tester, words);
    await tapOn(tester, key('keys.logInWithWords'));
    expect(core.session.value.userId, _account);
  });

  testWidgets('says what cannot be right while the user types', (tester) async {
    await _open(tester, _core());
    expect(find.text('已输入 0 个，共 12 个'), findsOneWidget);

    // The last one can still become a word.
    await _type(tester, 'able fore');
    expect(find.textContaining('词表里没有'), findsNothing);
    await _type(tester, 'able fore garden');
    expect(find.text('词表里没有“fore”，请检查'), findsOneWidget);
    await _type(tester, 'able forx');
    expect(find.text('词表里没有“forx”，请检查'), findsOneWidget);
    // From the other list.
    await _type(tester, 'able 山');
    expect(find.text('词表里没有“山”，请检查'), findsOneWidget);

    final words = MockMnemonics.words(_key);
    await _type(tester, [...words, 'able'].join(' '));
    expect(find.text('一共只有 12 个词，现在有 13 个'), findsOneWidget);
    await _type(tester, words.reversed.join(' '));
    expect(find.textContaining('这 12 个词对不上'), findsOneWidget);
    expect(_canLogIn(tester), isFalse);
  });

  testWidgets('completes the word that the user is typing', (tester) async {
    await _open(tester, _core());
    await _type(tester, 'forest ca');
    expect(key('keys.complete.candy'), findsOneWidget);
    await tapOn(tester, key('keys.complete.camera'));
    expect(_typed(tester), 'forest camera ');
    expect(find.byType(ActionChip), findsNothing);
    expect(find.text('已输入 2 个，共 12 个'), findsOneWidget);
    // Nothing to complete.
    await _type(tester, 'forest camera');
    expect(find.byType(ActionChip), findsNothing);
  });

  testWidgets('leaves alone what an input method still turns into words', (
    tester,
  ) async {
    await _open(tester, _core());
    await tester.showKeyboard(_field);
    // Pinyin on its way to the next word.
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: '山水huo',
        selection: TextSelection.collapsed(offset: 5),
        composing: TextRange(start: 2, end: 5),
      ),
    );
    await settle(tester);
    expect(find.text('已输入 2 个，共 12 个'), findsOneWidget);
    expect(find.byType(ActionChip), findsNothing);
  });

  testWidgets('never offers to register words that nobody has', (tester) async {
    final core = _core();
    await _open(tester, core);
    await _type(tester, MockMnemonics.text(9));
    await tapOn(tester, key('keys.logInWithWords'));
    expect(find.textContaining('$official 上没有这些词的账号'), findsOneWidget);
    expect(core.authApi.unregistered, isNull);
    expect(core.session.value.phase, SessionPhase.signedOut);

    // The message goes away with the next change.
    await _type(tester, MockMnemonics.text(_oldKey));
    expect(find.textContaining('上没有这些词的账号'), findsNothing);
    await tapOn(tester, key('keys.logInWithWords'));
    expect(find.textContaining('这个账号换过密钥'), findsOneWidget);
  });

  testWidgets('leads to a file when nothing shows whose words they are', (
    tester,
  ) async {
    final core = _core();
    await _open(tester, core);
    core.phone.serverError = MockKeyIdentityErrors.historyMissing;
    await _type(tester, MockMnemonics.text(_key));
    await tapOn(tester, key('keys.logInWithWords'));
    expect(find.textContaining('这 12 个词没有错'), findsOneWidget);
    expect(find.textContaining('$official 上却没有更换的记录'), findsOneWidget);
    expect(core.session.value.phase, SessionPhase.signedOut);
    core.phone.serverError = null;
    await tapOn(tester, key('keys.logInWithFile'));
    expect(find.byType(KeyFileLogInPage), findsOneWidget);
  });

  testWidgets('takes the account over from another phone', (tester) async {
    await _open(tester, _core(inUseElsewhere: true));
    await _type(tester, MockMnemonics.text(_key));
    await tapOn(tester, key('keys.logInWithWords'));
    expect(find.byType(BringOverPage), findsOneWidget);
  });

  testWidgets('warns against the words of a wallet', (tester) async {
    await _open(tester, _core());
    expect(find.textContaining('不要输入加密货币钱包的助记词'), findsOneWidget);
  });
}
