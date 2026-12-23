// SPDX-License-Identifier: AGPL-3.0-only

// The backups of the key identity on this phone: whether the 12 words and
// the key files that the user has are still good, and another key file.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/keys/account_backup.dart';
import 'package:usir_app/features/keys/key_file_check_page.dart';
import 'package:usir_app/features/keys/key_file_page.dart';
import 'package:usir_app/features/keys/key_words_check_page.dart';
import 'package:usir_app/features/security/account_and_backup_page.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';

const _password = 'correct horse battery';

/// The key of the account, the one it had before, and one of somebody else.
const _key = 5;
const _oldKey = 2;
const _otherKey = 9;

/// A phone with a key identity that has replaced its key once.
MockPhone _phone() {
  final phone = MockPhone.keyIdentity(key: _key);
  phone.serverKeys[phone.session.value.userId!] = [_oldKey, _key];
  return phone;
}

/// A file with [key], or one without any.
MockBackup _file(int? key) => MockBackup(
  userId: '@someone:usir.test',
  password: _password,
  key: key,
  keyFile: key != null,
  createdAtMs: pictureTime.millisecondsSinceEpoch,
);

/// Shows the page about the account on [phone]; the user has key files of
/// all the keys above.
Future<MockUsirApp> _start(WidgetTester tester, [MockPhone? phone]) async {
  final core = await showOn(
    tester,
    phone ?? _phone(),
    const AccountAndBackupPage(),
  );
  systemOf(tester).kept
    ..['good.usir'] = _file(_key)
    ..['old.usir'] = _file(_oldKey)
    ..['other.usir'] = _file(_otherKey)
    ..['messages.usir'] = _file(null);
  return core;
}

Future<void> _checkWords(WidgetTester tester, int key_) async {
  await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(key_));
  await tapOn(tester, key('keys.checkWords'));
}

Future<void> _checkFile(
  WidgetTester tester,
  String name, [
  String password = _password,
]) async {
  systemOf(tester).choice = name;
  await tapOn(tester, key('keyFile.pick'));
  await typeInto(tester, key('keyFile.password'), password);
  await tapOn(tester, key('keyFile.check'));
}

/// The user has made another key, which is not in place yet.
void _prepareNewKey(MockUsirApp core) =>
    core.securityApi.replacementKey = MockNewKey(
      phone: core.phone,
      userId: core.phone.session.value.userId!,
      key: _otherKey,
    );

void main() {
  setUpGoldens();

  pageGolden(
    'key_words_check',
    core: () => MockUsirApp(phone: _phone()),
    page: () => const KeyWordsCheckPage(),
    act: (tester) => _checkWords(tester, _otherKey),
  );

  late MockUsirApp shown;
  pageGolden(
    'key_file_check_earlier',
    core: () => shown = MockUsirApp(phone: _phone()),
    page: () =>
        KeyFileCheckPage(job: accountKeyFile(shown.securityApi), isNew: false),
    act: (tester) async {
      systemOf(tester).kept['key.usir'] = _file(_oldKey);
      await _checkFile(tester, 'key.usir');
    },
  );

  pageGolden(
    'key_words_good',
    core: () => MockUsirApp(phone: _phone()),
    page: () => const KeyWordsCheckPage(),
    act: (tester) => _checkWords(tester, _key),
  );

  group('the 12 words', () {
    testWidgets('open the account', (tester) async {
      await _start(tester);
      final system = systemOf(tester);
      await tapOn(tester, key('account.checkWords'));
      expect(system.screenHidden, isTrue);
      expect(canTap(tester, key('keys.checkWords')), isFalse);
      final words = MockMnemonics.words(_key);
      await typeInto(
        tester,
        key('keys.mnemonic'),
        words.sublist(0, 11).join(' '),
      );
      expect(canTap(tester, key('keys.checkWords')), isFalse);

      await _checkWords(tester, _key);
      expect(find.textContaining('它打得开这个账号'), findsOneWidget);
      await tapOn(tester, key('dialog.ok'));
      expect(find.byType(KeyWordsCheckPage), findsNothing);
      expect(system.screenHidden, isFalse);
    });

    testWidgets('are not the right ones', (tester) async {
      await _start(tester);
      await tapOn(tester, key('account.checkWords'));
      await _checkWords(tester, _oldKey);
      expect(find.textContaining('这份备份已经作废'), findsOneWidget);
      expect(key('dialog.ok'), findsNothing);

      await _checkWords(tester, _otherKey);
      expect(find.textContaining('这份备份已经作废'), findsNothing);
      expect(find.textContaining('是另一个密钥身份的'), findsOneWidget);
      // That was about other words.
      await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(_key));
      expect(find.textContaining('是另一个密钥身份的'), findsNothing);
    });

    testWidgets('are those of the key that comes next', (tester) async {
      final core = await _start(tester);
      _prepareNewKey(core);
      await tapOn(tester, key('account.checkWords'));
      await _checkWords(tester, _otherKey);
      expect(find.textContaining('这是新密钥的备份'), findsOneWidget);
      await tapOn(tester, key('dialog.ok'));
      expect(find.byType(KeyWordsCheckPage), findsNothing);
    });
  });

  group('a key file', () {
    testWidgets('opens the account', (tester) async {
      await _start(tester);
      final system = systemOf(tester);
      await tapOn(tester, key('account.checkFile'));
      await _checkFile(tester, 'good.usir', 'wrong');
      expect(find.textContaining('密码不对'), findsOneWidget);
      await _checkFile(tester, 'good.usir');
      expect(find.textContaining('它打得开这个账号'), findsOneWidget);
      await tapOn(tester, key('dialog.ok'));
      expect(find.byType(KeyFileCheckPage), findsNothing);
      expect(system.files, isEmpty, reason: 'copies are left in the cache');
    });

    testWidgets('is not the right one', (tester) async {
      await _start(tester);
      await tapOn(tester, key('account.checkFile'));
      await _checkFile(tester, 'old.usir');
      expect(find.textContaining('这份备份已经作废'), findsOneWidget);
      await _checkFile(tester, 'other.usir');
      expect(find.textContaining('这份备份已经作废'), findsNothing);
      expect(find.textContaining('是另一个密钥身份的密钥'), findsOneWidget);
      // A backup of a regular account.
      await _checkFile(tester, 'messages.usir');
      expect(find.textContaining('是另一个密钥身份的密钥'), findsNothing);
      expect(find.byType(KeyFileCheckPage), findsOneWidget);
      expect(key('dialog.ok'), findsNothing);
    });

    testWidgets('can be saved once more, and is read back', (tester) async {
      await _start(tester);
      final system = systemOf(tester);
      system.kept.clear();
      await tapOn(tester, key('account.saveFile'));
      await typeInto(tester, key('newPassword.typed'), _password);
      await typeInto(tester, key('newPassword.again'), _password);
      await tapOn(tester, key('keyFile.save'));
      expect(system.kept.values.single.key, _key);

      // Leaving out the check leaves the file as it is.
      expect(find.byType(KeyFileCheckPage), findsOneWidget);
      await goBack(tester);
      expect(find.byType(KeyFilePage), findsOneWidget);
      await tapOn(tester, key('keyFile.save'));
      await _checkFile(tester, system.kept.keys.single);
      await tapOn(tester, key('dialog.ok'));
      expect(find.byType(KeyFilePage), findsNothing);
      expect(find.byType(AccountAndBackupPage), findsOneWidget);
      expect(system.files, isEmpty);
    });
  });
}
