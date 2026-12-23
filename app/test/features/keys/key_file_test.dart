// SPDX-License-Identifier: AGPL-3.0-only

// A key file: saving it, reading it back, and logging in with it.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/keys/key_file_check_page.dart';
import 'package:usir_app/features/keys/key_file_log_in_page.dart';
import 'package:usir_app/features/keys/key_file_page.dart';
import 'package:usir_app/features/keys/key_log_in_page.dart';
import 'package:usir_app/features/keys/key_register_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart';
import 'pages.dart';

const _password = 'correct horse battery';

/// The key of the account in these tests, and one it had before.
const _key = 5;
const _oldKey = 2;
final _account = MockPhone.accountOf(_key, official);

/// A key file of [key], as [userId] would have it on a computer.
MockBackup _file({
  int? key = _key,
  String? userId,
  bool keyFile = true,
  UsirError? openError,
}) => MockBackup(
  userId: userId ?? _account,
  password: _password,
  key: key,
  keyFile: keyFile,
  createdAtMs: pictureTime.millisecondsSinceEpoch,
  openError: openError,
);

MockUsirApp _phoneWithAccount() {
  final core = newPhone();
  core.phone.serverKeys[_account] = [_oldKey, _key];
  return core;
}

Future<void> _typePassword(WidgetTester tester, String text) async {
  await typeInto(tester, key('newPassword.typed'), text);
  await typeInto(tester, key('newPassword.again'), text);
}

Future<void> _check(WidgetTester tester, String password) async {
  await typeInto(tester, key('keyFile.password'), password);
  await tapOn(tester, key('keyFile.check'));
}

Future<void> _open(WidgetTester tester, String password) async {
  await tapOn(tester, key('keyFile.pick'));
  await typeInto(tester, key('keyFile.password'), password);
  await tapOn(tester, key('keyFile.open'));
}

/// Starts the app on [core] and goes to the page for logging in with a
/// file.
Future<FakeSystem> _startLogIn(WidgetTester tester, MockUsirApp core) async {
  await startApp(tester, core);
  await tapOn(tester, key('welcome.key'));
  await tapOn(tester, key('keys.logIn'));
  await tapOn(tester, key('keys.logInWithFile'));
  return systemOf(tester);
}

void main() {
  setUpGoldens();

  KeyFilePage filePage() =>
      KeyFilePage(job: setupOf(MnemonicLanguage.english).file);

  pageGolden(
    'key_file',
    page: filePage,
    act: (tester) async {
      await typeInto(tester, key('newPassword.typed'), '123456789012');
      await typeInto(tester, key('newPassword.again'), '1235');
    },
  );

  pageGolden(
    'key_file_generated',
    page: filePage,
    act: (tester) async {
      systemOf(tester).closesDialog = true;
      await tapOn(tester, key('newPassword.generate'));
      await tapOn(tester, key('keyFile.save'));
    },
  );

  late MockPhone phone;
  pageGolden(
    'key_file_check',
    core: () {
      final core = newPhone();
      phone = core.phone;
      return core;
    },
    page: () => KeyFileCheckPage(
      job: setupOf(MnemonicLanguage.english, phone: phone).file,
    ),
    act: (tester) async {
      systemOf(tester).kept['key.usir'] = _file();
      await tapOn(tester, key('keyFile.pick'));
      await _check(tester, 'wrong');
    },
  );

  pageGolden('key_file_log_in', page: () => const KeyFileLogInPage());

  pageGolden(
    'key_file_account',
    core: _phoneWithAccount,
    page: () => const KeyFileLogInPage(),
    act: (tester) async {
      systemOf(tester).kept['key.usir'] = _file();
      await _open(tester, _password);
    },
  );

  pageGolden(
    'key_file_no_key',
    core: _phoneWithAccount,
    page: () => const KeyFileLogInPage(),
    act: (tester) async {
      systemOf(tester).kept['backup.usir'] = _file(
        key: null,
        userId: '@umockaccountaaaa:$official',
        keyFile: false,
      );
      await _open(tester, _password);
    },
  );

  group('a key file of a new key', () {
    Future<(MockUsirApp, FakeSystem)> start(WidgetTester tester) async {
      final core = newPhone();
      await startApp(tester, core);
      await makeKey(tester);
      await tapOn(tester, key('keys.file'));
      return (core, systemOf(tester));
    }

    testWidgets('is a backup once it has been read back', (tester) async {
      final (core, system) = await start(tester);
      expect(system.screenHidden, isTrue);
      await _typePassword(tester, _password);
      await withClock(
        Clock.fixed(pictureTime),
        () => tapOn(tester, key('keyFile.save')),
      );

      // The name says what it is and from when, and not whose.
      expect(system.kept.keys.single, 'U社密钥文件 2026-07-01.usir');
      expect(find.byType(KeyFileCheckPage), findsOneWidget);
      expect(waitingKey(core).isBackedUp, isFalse);
      expect(canTap(tester, key('keyFile.check')), isFalse);

      await tapOn(tester, key('keyFile.pick'));
      expect(find.text('U社密钥文件 2026-07-01.usir'), findsOneWidget);
      await _check(tester, _password);
      expect(find.byType(KeyRegisterPage), findsOneWidget);
      expect(waitingKey(core).isBackedUp, isTrue);
      expect(system.screenHidden, isFalse);
      expect(system.files, isEmpty, reason: 'copies are left in the cache');

      await tapOn(tester, key('keys.register'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });

    testWidgets('has a password that the app makes up', (tester) async {
      final (core, system) = await start(tester);
      final copied = <String>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            final data = call.arguments as Map<Object?, Object?>;
            copied.add(data['text']! as String);
          }
          return null;
        },
      );
      String shown() => tester
          .widget<Text>(key('newPassword.madeUp'))
          .textSpan!
          .toPlainText();

      await typeInto(tester, key('newPassword.typed'), 'short');
      await tapOn(tester, key('newPassword.generate'));
      final first = shown();
      await tapOn(tester, key('newPassword.another'));
      final password = shown();
      expect(password, isNot(first));

      // Only the user puts it on the clipboard.
      expect(copied, isEmpty);
      await tapOn(tester, key('newPassword.copy'));
      expect(copied, [password]);

      await tapOn(tester, key('keyFile.save'));
      expect(system.kept.values.single.password, password);
      await tapOn(tester, key('keyFile.pick'));
      await _check(tester, password);
      expect(waitingKey(core).isBackedUp, isTrue);
    });

    testWidgets('needs a good password, typed twice', (tester) async {
      await start(tester);
      bool canSave() => canTap(tester, key('keyFile.save'));
      expect(canSave(), isFalse);
      await _typePassword(tester, 'elevenchars');
      expect(find.text('至少 12 个字符'), findsOneWidget);
      expect(canSave(), isFalse);
      await _typePassword(tester, '123456789012');
      expect(find.textContaining('太好猜了'), findsOneWidget);
      expect(canSave(), isFalse);

      await typeInto(tester, key('newPassword.typed'), _password);
      expect(find.text('这个密码可以用'), findsOneWidget);
      expect(find.text('和上面的不一样'), findsOneWidget);
      // Nothing is wrong yet while it is being typed.
      await typeInto(tester, key('newPassword.again'), 'correct h');
      expect(find.text('和上面的不一样'), findsNothing);
      expect(canSave(), isFalse);
      await typeInto(tester, key('newPassword.again'), _password);
      expect(canSave(), isTrue);

      await tapOn(tester, key('newPassword.generate'));
      expect(canSave(), isTrue);
      await tapOn(tester, key('newPassword.own'));
      expect(canSave(), isFalse);
    });

    testWidgets('is not saved when the user closes the dialog', (tester) async {
      final (_, system) = await start(tester);
      await _typePassword(tester, _password);
      system.closesDialog = true;
      await tapOn(tester, key('keyFile.save'));
      expect(find.byType(KeyFileCheckPage), findsNothing);
      expect(find.text('文件还没有存下来。'), findsOneWidget);
      expect(system.files, isEmpty);

      system
        ..closesDialog = false
        ..fileError = const UsirError(
          kind: ErrorKind.internal,
          code: 'USIR_ARCHIVE_STORAGE_FULL',
          message: 'no space left',
        );
      await tapOn(tester, key('keyFile.save'));
      expect(find.text('文件还没有存下来。'), findsNothing);
      expect(find.textContaining('存储空间不够'), findsOneWidget);
      expect(system.files, isEmpty);

      system.fileError = null;
      await tapOn(tester, key('keyFile.save'));
      expect(find.byType(KeyFileCheckPage), findsOneWidget);
    });

    testWidgets('has to be the right one, with its password', (tester) async {
      final (core, system) = await start(tester);
      await _typePassword(tester, _password);
      await tapOn(tester, key('keyFile.save'));
      final right = system.kept.keys.single;
      system.kept
        ..['another.usir'] = _file(key: _oldKey)
        ..['photo.jpg'] = _file(openError: MockBackupErrors.notABackup)
        ..['cut.usir'] = _file(openError: MockBackupErrors.damaged);

      await tapOn(tester, key('keyFile.pick'));
      expect(find.text('cut.usir'), findsOneWidget);
      await _check(tester, _password);
      expect(find.textContaining('文件坏了或者不完整'), findsOneWidget);

      system.choice = 'photo.jpg';
      await tapOn(tester, key('keyFile.pick'));
      // The error was about the file before.
      expect(find.textContaining('文件坏了或者不完整'), findsNothing);
      await _check(tester, _password);
      expect(find.textContaining('这不是这个 App 存的文件'), findsOneWidget);

      system.choice = 'another.usir';
      await tapOn(tester, key('keyFile.pick'));
      await _check(tester, _password);
      expect(find.textContaining('里面是另一把密钥'), findsOneWidget);

      // Closing the dialog keeps the file from before.
      system.choice = 'nothing';
      await tapOn(tester, key('keyFile.pick'));
      expect(find.text('another.usir'), findsOneWidget);

      // One that cannot be a key file is not even copied.
      system.kept['video.mp4'] = _file();
      system.sizes['video.mp4'] = 2 << 30;
      system.choice = 'video.mp4';
      await tapOn(tester, key('keyFile.pick'));
      expect(find.text('another.usir'), findsOneWidget);
      expect(find.textContaining('这不是这个 App 存的文件'), findsOneWidget);
      expect(system.files, hasLength(1));

      system.choice = right;
      await tapOn(tester, key('keyFile.pick'));
      expect(find.textContaining('里面是另一把密钥'), findsNothing);
      await _check(tester, 'correct horse');
      expect(find.textContaining('密码不对'), findsOneWidget);
      expect(waitingKey(core).isBackedUp, isFalse);
      // One copy at a time.
      expect(system.files, hasLength(1));

      await _check(tester, _password);
      expect(find.byType(KeyRegisterPage), findsOneWidget);
      expect(system.files, isEmpty);
    });

    testWidgets('can be checked when it was saved before', (tester) async {
      final core = newPhone();
      core.authApi.unregistered = MockNewKey(
        phone: core.phone,
        userId: _account,
        key: _key,
      );
      await startApp(tester, core);
      systemOf(tester).kept['key.usir'] = _file();
      await tapOn(tester, key('waitingKey.go'));
      await tapOn(tester, key('keys.file'));
      await tapOn(tester, key('keyFile.saved'));
      await tapOn(tester, key('keyFile.pick'));
      await _check(tester, _password);
      expect(find.byType(KeyRegisterPage), findsOneWidget);
    });
  });

  group('logging in with a file', () {
    testWidgets('shows whose account it is first', (tester) async {
      final core = _phoneWithAccount();
      final system = await _startLogIn(tester, core);
      expect(system.screenHidden, isTrue);
      system.kept['key.usir'] = _file();
      expect(canTap(tester, key('keyFile.open')), isFalse);
      await _open(tester, _password);
      expect(find.text(_account), findsOneWidget);
      expect(find.text(official), findsOneWidget);
      expect(find.textContaining('登进去就是他的账号'), findsOneWidget);
      expect(core.session.value.userId, isNull);

      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('keyFile.logIn'));
      expect(find.textContaining('连不上服务器'), findsOneWidget);
      core.phone.serverError = null;
      await tapOn(tester, key('keyFile.logIn'));
      expect(core.session.value.userId, _account);
      expect(find.byType(HomeTabs), findsOneWidget);
      expect(system.files, isEmpty);
      expect(system.screenHidden, isFalse);
    });

    testWidgets('goes to the server of the account', (tester) async {
      final core = newPhone(
        servers: [
          MockServer(),
          MockServer(name: own),
        ],
      );
      final account = MockPhone.accountOf(_key, own);
      core.phone.serverKeys[account] = [_key];
      final system = await _startLogIn(tester, core);
      system.kept['backup.usir'] = _file(userId: account, keyFile: false);
      await _open(tester, _password);
      expect(find.text(own), findsOneWidget);
      await tapOn(tester, key('keyFile.logIn'));
      expect(core.session.value.userId, account);
    });

    testWidgets('says why it does not work', (tester) async {
      final core = _phoneWithAccount();
      final system = await _startLogIn(tester, core);
      system.kept['key.usir'] = _file(key: _oldKey);
      await _open(tester, 'wrong');
      expect(find.textContaining('密码不对'), findsOneWidget);
      expect(find.byType(KeyFileAccountPage), findsNothing);
      await typeInto(tester, key('keyFile.password'), _password);
      expect(find.textContaining('密码不对'), findsNothing);
      await tapOn(tester, key('keyFile.open'));
      await tapOn(tester, key('keyFile.logIn'));
      expect(find.textContaining('这个账号换过密钥'), findsOneWidget);

      await goBack(tester);
      system.kept['regular.usir'] = _file(key: null, keyFile: false);
      await _open(tester, _password);
      expect(find.textContaining('请先用原来的方式登录'), findsOneWidget);
      expect(key('keyFile.logIn'), findsNothing);

      await goBack(tester);
      await goBack(tester);
      expect(find.byType(KeyLogInPage), findsOneWidget);
      expect(system.files, isEmpty);
    });
  });
}
