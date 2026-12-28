// SPDX-License-Identifier: AGPL-3.0-only

// Opening a backup file or a key file, and what the user can do with it.

@TestOn('linux')
library;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/backup/archive_page.dart';
import 'package:usir_app/features/backup/backup_file_page.dart';
import 'package:usir_app/features/backup/backup_page.dart';
import 'package:usir_app/features/backup/open_file_page.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/keys/key_file_log_in_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart' show newPhone, startApp;
import '../me/pages.dart';
import 'pages.dart';

/// A key identity that has replaced its key.
const _key = 5;
const _oldKey = 2;
final _keyAccount = MockPhone.accountOf(_key, 'usir.test');

MockPhone _keyPhone() =>
    MockPhone.keyIdentity(key: _key)..serverKeys[_keyAccount] = [_oldKey, _key];

/// Not everything came over.
const _report = TransferReport(
  conversations: 12,
  messages: 4821,
  messageKeys: 90,
  files: 356,
  leftOut: 3,
  needsUpdate: true,
  unsent: 2,
  noMessageKeys: false,
);

void main() {
  setUpGoldens();

  /// Draws what the page shows about [file] on [phone].
  void picture(
    String name,
    MockPhone Function() phone,
    MockBackup file, {
    Future<void> Function(WidgetTester tester)? act,
    Size size = const Size(360, 780),
  }) => pageGolden(
    name,
    size: size,
    core: () => MockUsirApp(phone: phone()),
    page: () => const OpenBackupPage(),
    act: (tester) async {
      systemOf(tester).kept['U社备份 2026-06-20.usir'] = file;
      await openFile(tester);
      await act?.call(tester);
    },
  );

  pageGolden(
    'backup_open',
    page: () => const OpenBackupPage(),
    act: (tester) async {
      systemOf(tester).kept['U社备份 2026-06-20.usir'] = backupOf(account);
      await openFile(tester, secret: 'wrong');
    },
  );

  picture('backup_file', MockPhone.regular, backupOf(account));

  picture('backup_file_before', _keyPhone, backupOf(_keyAccount, key: _oldKey));

  // The user has logged in again without a connection to the server, which has
  // to say whose keys are in the file.
  picture(
    'backup_file_not_checked',
    () =>
        MockPhone.regular(encryption: EncryptionState.notHeld)
          ..serverError = MockErrors.offline,
    backupOf(account),
  );

  picture(
    'backup_file_log_in',
    MockPhone.new,
    backupOf(_keyAccount, key: _key),
  );

  picture(
    'backup_file_key',
    _keyPhone,
    backupOf(_keyAccount, key: _key, keyFile: true),
  );

  picture(
    'backup_imported',
    MockPhone.regular,
    backupOf(account, report: _report),
    act: (tester) => tapOn(tester, key('backup.import')),
  );

  late MockUsirApp full;
  pageGolden(
    'backup_files_left',
    core: () => full = MockUsirApp(phone: MockPhone.regular()),
    page: () => const OpenBackupPage(),
    act: (tester) async {
      systemOf(tester).kept['U社备份 2026-06-20.usir'] = backupOf(account);
      await openFile(tester);
      full.backupApi.holdTasks = true;
      await tapOn(tester, key('backup.import'));
      final task = full.backupApi.transfers.single
        ..report(progressOf(110, stage: 'files'));
      await settle(tester);
      task.finish(MockBackupErrors.filesDoNotFit);
      await settle(tester);
    },
  );

  /// Opens [file] from the page about backups.
  Future<(MockUsirApp, FakeSystem)> start(
    WidgetTester tester,
    MockPhone phone,
    MockBackup file,
  ) async {
    final core = await showOn(tester, phone, const BackupPage());
    final system = systemOf(tester)..kept['backup.usir'] = file;
    await tapOn(tester, key('backup.open'));
    await openFile(tester);
    return (core, system);
  }

  testWidgets('opens with its password', (tester) async {
    final core = await showOn(
      tester,
      MockPhone.regular(),
      const OpenBackupPage(),
    );
    final system = systemOf(tester);
    expect(system.screenHidden, isTrue);
    system.kept
      ..['photo.jpg'] = backupOf(
        account,
        openError: MockBackupErrors.notABackup,
      )
      ..['newer.usir'] = backupOf(
        account,
        openError: MockBackupErrors.newerFormat,
      )
      ..['backup.usir'] = backupOf(account);
    for (final (name, secret, text) in [
      ('photo.jpg', password, '这不是这个 App 存的文件'),
      ('newer.usir', password, '请更新 App 再打开'),
      ('backup.usir', 'wrong', '密码不对'),
    ]) {
      system.choice = name;
      await openFile(tester, secret: secret);
      expect(find.textContaining(text), findsOneWidget, reason: name);
      expect(find.byType(BackupFilePage), findsNothing);
    }
    await openFile(tester);
    expect(find.text(account), findsOneWidget);
    expect(find.text('2026年6月20日 09:05'), findsOneWidget);
    expect(system.screenHidden, isFalse);
    expect(core.backupApi.transfers, isEmpty);

    // It stays open as long as its page, and leaves nothing behind.
    expect(system.files, hasLength(1));
    final page = tester.widget<BackupFilePage>(find.byType(BackupFilePage));
    final file = page.backup.file as MockBackupFile;
    await goBack(tester);
    expect(file.isDisposed, isFalse);
    // The password is typed anew.
    expect(system.screenHidden, isTrue);
    expect(canTap(tester, key('file.open')), isFalse);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(file.isDisposed, isTrue);
    expect(system.files, isEmpty);
  });

  group('a backup of the account', () {
    testWidgets('is imported', (tester) async {
      final (core, system) = await start(
        tester,
        MockPhone.regular(),
        backupOf(account),
      );
      core.backupApi.holdTasks = true;
      expect(find.text('只导入自己导出的文件'), findsOneWidget);
      await tapOn(tester, key('backup.import'));
      final task = core.backupApi.transfers.single;
      task.report(progressOf(20, stage: 'check'));
      await settle(tester);
      expect(find.text('正在检查文件'), findsOneWidget);
      task.report(progressOf(200));
      await settle(tester);
      expect(find.text('正在处理聊天记录'), findsOneWidget);
      expect(find.text('200 MB，共 340 MB'), findsOneWidget);
      task.report(progressOf(260, stage: 'files'));
      await settle(tester);
      expect(find.text('正在处理图片和文件'), findsOneWidget);
      task.finish();
      await settle(tester);
      expect(find.textContaining('40 条消息都在这台手机上了'), findsOneWidget);
      expect(find.textContaining('还有 12 个图片、语音和文件'), findsOneWidget);
      for (final text in ['读不出来', '坏了', '更新 App', '没发出去', '更换密钥']) {
        expect(find.textContaining(text), findsNothing, reason: text);
      }
      await tapOn(tester, key('backup.done'));
      expect(find.byType(OpenFilePage), findsNothing);
      expect(key('backup.export'), findsOneWidget);
      expect(system.files, isEmpty);
    });

    testWidgets('says what did not come over', (tester) async {
      await start(
        tester,
        MockPhone.regular(),
        backupOf(account, report: _report),
      );
      await tapOn(tester, key('backup.import'));
      expect(find.textContaining('4821 条消息'), findsOneWidget);
      expect(find.textContaining('还有 356 个图片、语音和文件'), findsOneWidget);
      expect(find.textContaining('有 3 处读不出来'), findsOneWidget);
      expect(find.text('还有这一版 App 读不了的内容'), findsOneWidget);
      expect(find.text('有 2 条消息还没发出去'), findsOneWidget);
    });

    testWidgets('that is damaged is imported as far as it goes', (
      tester,
    ) async {
      final (core, _) = await start(
        tester,
        MockPhone.regular(),
        backupOf(account, damaged: true),
      );
      await tapOn(tester, key('backup.import'));
      expect(find.text('文件坏了，或者不完整'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(find.textContaining('读不出来'), findsNothing);
      expect(core.backupApi.transfers, hasLength(1));

      await tapOn(tester, key('backup.import'));
      await tapOn(tester, agree);
      expect(core.backupApi.transfers, hasLength(3));
      expect(find.text('导入好了'), findsOneWidget);
      expect(find.textContaining('坏掉的地方往后的都没有导入'), findsOneWidget);
    });

    testWidgets('keeps what came over when the user stops it', (tester) async {
      final (core, _) = await start(
        tester,
        MockPhone.regular(),
        backupOf(account),
      );
      core.backupApi.holdTasks = true;
      await tapOn(tester, key('backup.import'));
      await tapOn(tester, key('transfer.stop'));
      core.backupApi.transfers.single.finish(MockErrors.cancelled);
      await settle(tester);
      expect(find.textContaining('已经导入的会留着'), findsOneWidget);

      await tapOn(tester, key('backup.import'));
      core.backupApi.transfers.last.finish();
      await settle(tester);
      expect(find.text('导入好了'), findsOneWidget);
    });

    testWidgets('goes on once there is space again', (tester) async {
      final (core, _) = await start(
        tester,
        MockPhone.regular(),
        backupOf(account),
      );
      core.backupApi.holdTasks = true;
      await tapOn(tester, key('backup.import'));
      core.backupApi.transfers.single.finish(MockErrors.storageFull);
      await settle(tester);
      expect(find.textContaining('已经导入的会留着'), findsOneWidget);
      expect(find.textContaining('什么也没有保存'), findsNothing);

      // Now there is some for the messages, but not for all of the pictures.
      await tapOn(tester, key('backup.import'));
      core.backupApi.transfers.last.finish(MockBackupErrors.filesDoNotFit);
      await settle(tester);
      expect(find.text('消息都在这台手机上了'), findsOneWidget);
      expect(find.textContaining('这台手机放不下'), findsOneWidget);
      expect(find.textContaining('都还在这个文件里'), findsOneWidget);
      // Nobody has said how much that is.
      expect(find.text('还缺'), findsNothing);

      await tapOn(tester, key('filesLeft.again'));
      core.backupApi.transfers.last.finish();
      await settle(tester);
      expect(find.text('导入好了'), findsOneWidget);
    });

    testWidgets('has every message when it stops at the pictures', (
      tester,
    ) async {
      final (core, _) = await start(
        tester,
        MockPhone.regular(),
        backupOf(account),
      );
      core.backupApi.holdTasks = true;
      await tapOn(tester, key('backup.import'));
      final task = core.backupApi.transfers.single;
      task.report(progressOf(320, stage: 'files'));
      await settle(tester);
      await tapOn(tester, key('transfer.stop'));
      task.finish(MockErrors.cancelled);
      await settle(tester);
      expect(find.text('消息都在这台手机上了'), findsOneWidget);
      expect(find.text('图片、语音和文件还缺一些。'), findsOneWidget);
      expect(find.text('大约 20 MB'), findsOneWidget);
      expect(find.textContaining('腾出一些地方'), findsNothing);
      await tapOn(tester, key('filesLeft.go'));
      expect(find.byType(BackupPage), findsOneWidget);
    });

    testWidgets('is not imported once it is not of the account any more', (
      tester,
    ) async {
      final (core, _) = await start(
        tester,
        MockPhone.regular(),
        backupOf(account),
      );
      core.backupApi.holdTasks = true;
      await tapOn(tester, key('backup.import'));
      core.backupApi.transfers.single.finish(MockBackupErrors.notOwn);
      await settle(tester);
      expect(find.textContaining('这个文件不能导入'), findsOneWidget);
    });
  });

  testWidgets('of before a new key only gives its messages', (tester) async {
    await start(tester, _keyPhone(), backupOf(_keyAccount, key: _oldKey));
    expect(find.text('这是更换密钥以前导出的'), findsOneWidget);
    expect(find.textContaining('不能证明是谁发的'), findsOneWidget);
    await tapOn(tester, key('backup.import'));
    expect(find.text('导入好了'), findsOneWidget);
  });

  testWidgets('that nobody can vouch for can only be read', (tester) async {
    for (final (phone, file, why) in [
      (MockPhone(), backupOf(account), '先登录这个账号'),
      (MockPhone.regular(), backupOf('@somebody:usir.test'), '是另一个账号'),
      (
        MockPhone.regular()..encryptionIdentity = 2,
        backupOf(account),
        '不是这个账号现在用的',
      ),
      (
        MockPhone.regular()
          ..encryptionIdentity = 2
          ..endSession(SessionReason.loggedOut),
        backupOf(account),
        '先重新登录',
      ),
      // Logging in again helps none of these.
      for (final reason in [
        SessionReason.accountDeleted,
        SessionReason.accountGone,
      ])
        (
          MockPhone.regular()
            ..encryptionIdentity = 2
            ..endSession(reason),
          backupOf(account),
          '服务器上没有这个账号了',
        ),
      (
        MockPhone.regular()
          ..encryptionIdentity = 2
          ..endSession(SessionReason.accountSuspended),
        backupOf(account),
        '不是这个账号现在用的',
      ),
    ]) {
      await start(tester, phone, file);
      expect(find.text('这份文件只能打开来看'), findsOneWidget, reason: why);
      expect(find.textContaining(why), findsOneWidget);
      expect(key('backup.import'), findsNothing, reason: why);
      expect(key('backup.logIn'), findsNothing, reason: why);
      await tapOn(tester, key('backup.read'));
      expect(find.byType(ArchivePage), findsOneWidget, reason: why);
    }
  });

  testWidgets('asks again when nobody could tell whose it is', (tester) async {
    final phone = MockPhone.regular(encryption: EncryptionState.notHeld)
      ..serverError = MockErrors.offline;
    await start(tester, phone, backupOf(account));
    expect(find.text('还不知道能不能导入'), findsOneWidget);
    expect(key('backup.import'), findsNothing);
    expect(key('backup.read'), findsOneWidget);
    await tapOn(tester, key('backup.check'));
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(key('backup.import'), findsNothing);

    phone.serverError = null;
    await tapOn(tester, key('backup.check'));
    expect(find.byType(ErrorNotice), findsNothing);
    expect(key('backup.check'), findsNothing);
    expect(find.text('只导入自己导出的文件'), findsOneWidget);
    await tapOn(tester, key('backup.import'));
    expect(find.text('导入好了'), findsOneWidget);
  });

  testWidgets('follows the account on the phone', (tester) async {
    final (core, _) = await start(
      tester,
      MockPhone.regular(),
      backupOf(account),
    );
    expect(key('backup.import'), findsOneWidget);
    core.phone.encryptionIdentity = 2;
    core.phone.updateSecurity(encryption: EncryptionState.ready);
    await settle(tester);
    expect(key('backup.import'), findsNothing);
    expect(key('backup.read'), findsOneWidget);
  });

  group('a key file', () {
    MockBackup keyFile(int key) =>
        backupOf(_keyAccount, key: key, keyFile: true);

    testWidgets('has nothing to read', (tester) async {
      for (final (phone, file, text) in [
        (_keyPhone(), keyFile(_key), '它是这个账号的密钥文件，打得开'),
        (_keyPhone(), keyFile(_oldKey), '这份备份已经作废'),
        (_keyPhone(), keyFile(9), '这个文件里是另一个密钥身份的密钥'),
        (MockPhone.regular(), keyFile(_key), '这个文件里是另一个密钥身份的密钥'),
      ]) {
        await start(tester, phone, file);
        expect(find.text('这是一个密钥文件'), findsOneWidget, reason: text);
        expect(find.textContaining(text), findsOneWidget);
        for (final way in ['read', 'import', 'logIn']) {
          expect(key('backup.$way'), findsNothing, reason: '$text: $way');
        }
      }
    });
  });

  testWidgets('of a key identity logs in on a new phone', (tester) async {
    final core = newPhone();
    core.phone.serverKeys[_keyAccount] = [_oldKey, _key];
    await startApp(tester, core);
    expect(find.byType(WelcomePage), findsOneWidget);
    systemOf(tester).kept['backup.usir'] = backupOf(_keyAccount, key: _key);
    await tapOn(tester, key('welcome.backup'));
    await openFile(tester);
    expect(find.textContaining('先登录这个账号'), findsOneWidget);
    expect(key('backup.read'), findsOneWidget);

    await tapOn(tester, key('backup.logIn'));
    expect(find.byType(KeyFileAccountPage), findsOneWidget);
    await tapOn(tester, key('keyFile.logIn'));
    expect(core.session.value.userId, _keyAccount);
    // The messages in it are still to come.
    expect(find.byType(BringOverPage), findsOneWidget);
    expect(systemOf(tester).files, hasLength(1));
    expect(find.textContaining('2026年6月20日 09:05'), findsOneWidget);
    await tapOn(tester, key('moving.fileHere'));
    await tapOn(tester, key('backup.import'));
    await tapOn(tester, key('backup.done'));
    expect(find.textContaining('带过来了'), findsOneWidget);
    await tapOn(tester, key('moving.start'));
    expect(find.byType(HomeTabs), findsOneWidget);
    expect(systemOf(tester).files, isEmpty);
  });
}
