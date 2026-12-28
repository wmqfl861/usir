// SPDX-License-Identifier: AGPL-3.0-only

// Writing a backup file, and saving it where the user wants it.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/backup/backup_page.dart';
import 'package:usir_app/features/backup/export_backup_page.dart';
import 'package:usir_app/features/keys/replace_key_page.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';
import 'pages.dart';

const _storageFull = UsirError(
  kind: ErrorKind.internal,
  code: 'USIR_ARCHIVE_STORAGE_FULL',
  message: 'no space left',
);

/// Taps at the time of the pictures, which goes into the name of the file.
Future<void> _keep(WidgetTester tester) => withClock(
  Clock.fixed(pictureTime),
  () => tapOn(tester, key('export.keep')),
);

void main() {
  setUpGoldens();

  /// Long enough for all of the page.
  final tall = Size(phone.width, 1060);

  pageGolden(
    'backup_export',
    size: tall,
    core: () => MockUsirApp(phone: MockPhone.regular()),
    page: () => const ExportBackupPage(),
    act: (tester) => tapOn(tester, key('newPassword.generate')),
  );

  pageGolden(
    'backup_export_no_key',
    size: tall,
    core: () => MockUsirApp(
      phone: MockPhone.keyIdentity()
        ..key = null
        ..endSession(SessionReason.loggedOut),
    ),
    page: () => const ExportBackupPage(),
  );

  pageGolden(
    'backup_export_logged_out',
    size: tall,
    core: () => MockUsirApp(
      phone: MockPhone.regular()..endSession(SessionReason.deviceGone),
    ),
    page: () => const ExportBackupPage(),
  );

  late MockUsirApp exporting;
  pageGolden(
    'backup_exporting',
    core: () =>
        exporting = MockUsirApp(phone: MockPhone.regular())
          ..backupApi.holdTasks = true,
    page: () => const ExportBackupPage(),
    act: (tester) async {
      await typeNewPassword(tester, password);
      await tapOn(tester, key('export.go'));
      exporting.backupApi.transfers.last.report(progressOf(120));
    },
  );

  pageGolden(
    'backup_export_keep',
    core: () => MockUsirApp(phone: MockPhone.regular()),
    page: () => const ExportBackupPage(),
    act: (tester) async {
      await typeNewPassword(tester, password);
      await tapOn(tester, key('export.go'));
      systemOf(tester).closesDialog = true;
      await tapOn(tester, key('export.keep'));
    },
  );

  pageGolden(
    'backup_export_no_space',
    size: tall,
    core: () =>
        MockUsirApp(phone: MockPhone.regular())
          ..backupApi.lacksSpaceForFiles = true,
    page: () => const ExportBackupPage(),
    act: (tester) async {
      await typeNewPassword(tester, password);
      await tapOn(tester, key('export.go'));
    },
  );

  pageGolden(
    'backup_export_done',
    core: () => MockUsirApp(phone: MockPhone.regular()),
    page: () => const ExportBackupPage(),
    act: (tester) async {
      await typeNewPassword(tester, password);
      await tapOn(tester, key('export.go'));
      await tapOn(tester, key('export.keep'));
    },
  );

  /// Opens the page from the one before it.
  Future<(MockUsirApp, FakeSystem)> start(
    WidgetTester tester,
    MockPhone phone,
  ) async {
    final core = await showOn(tester, phone, const BackupPage());
    await tapOn(tester, key('backup.export'));
    return (core, systemOf(tester));
  }

  testWidgets('writes everything, and the user puts it away', (tester) async {
    final (core, system) = await start(tester, MockPhone.keyIdentity(key: 3));
    expect(system.screenHidden, isTrue);
    expect(canTap(tester, key('export.go')), isFalse);
    await typeNewPassword(tester, password);
    await tapOn(tester, key('export.go'));
    // Whoever has the file and the password has the account.
    expect(system.ownerReasons, ['导出备份文件']);
    expect(system.screenHidden, isFalse);
    expect(system.kept, isEmpty);

    await _keep(tester);
    final MapEntry(key: name, value: file) = system.kept.entries.single;
    expect(name, 'U社备份 2026-07-01.usir');
    expect((file.password, file.key), (password, 3));
    expect(find.textContaining('里面有 40 条消息'), findsOneWidget);
    expect(find.textContaining('还有 12 个图片、语音和文件'), findsOneWidget);
    expect(find.textContaining('读不出来'), findsNothing);
    expect(find.textContaining('没有写进去'), findsNothing);

    await tapOn(tester, key('export.done'));
    expect(find.byType(ExportBackupPage), findsNothing);
    // Nothing stays in the app.
    expect(system.files, isEmpty);
    expect(core.backupApi.transfers, hasLength(1));
  });

  testWidgets('leaves the pictures out when there is no space for them', (
    tester,
  ) async {
    final (core, system) = await start(tester, MockPhone.regular());
    core.backupApi.lacksSpaceForFiles = true;
    await typeNewPassword(tester, password);
    await tapOn(tester, key('export.go'));
    expect(find.text('这台手机放不下这份备份文件'), findsOneWidget);
    expect(find.textContaining('什么也没有保存'), findsNothing);
    expect(system.files, isEmpty);

    // The password is still there, and nothing goes without the owner.
    system.owner = OwnerCheck.closed;
    await tapOn(tester, key('export.withoutFiles'));
    expect(core.backupApi.transfers, hasLength(1));
    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('export.withoutFiles'));
    await _keep(tester);
    expect(system.kept.values.single.password, password);
    expect(find.text('里面有 40 条消息，来自 2 个聊天和频道。'), findsOneWidget);
    expect(find.textContaining('图片、语音和文件这次没有写进去'), findsOneWidget);
  });

  testWidgets('has no space for the messages either', (tester) async {
    final (core, _) = await start(tester, MockPhone.regular());
    core.backupApi.holdTasks = true;
    await typeNewPassword(tester, password);
    await tapOn(tester, key('export.go'));
    core.backupApi.transfers.single.finish(MockBackupErrors.filesDoNotFit);
    await settle(tester);
    await tapOn(tester, key('export.withoutFiles'));
    core.backupApi.transfers.last.finish(MockErrors.storageFull);
    await settle(tester);
    expect(key('export.withoutFiles'), findsNothing);
    expect(find.textContaining('存储空间不够'), findsOneWidget);

    // The user has made some, and exports everything again.
    core.backupApi.holdTasks = false;
    await tapOn(tester, key('export.go'));
    await _keep(tester);
    expect(find.textContaining('还有 12 个图片、语音和文件'), findsOneWidget);
    expect(find.textContaining('没有写进去'), findsNothing);
  });

  testWidgets('nobody else can export the account', (tester) async {
    final (core, system) = await start(tester, MockPhone.regular());
    system.owner = OwnerCheck.closed;
    await typeNewPassword(tester, password);
    await tapOn(tester, key('export.go'));
    expect(core.backupApi.transfers, isEmpty);
    expect(system.files, isEmpty);
    // The password is still there.
    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('export.go'));
    expect(core.backupApi.transfers, hasLength(1));
  });

  testWidgets('says what the file and the password are good for', (
    tester,
  ) async {
    await start(tester, MockPhone.keyIdentity());
    expect(find.textContaining('还能登录你的账号'), findsOneWidget);
    expect(find.textContaining('要更换密钥'), findsOneWidget);

    await start(tester, MockPhone.regular());
    expect(find.textContaining('还有办法冒充你'), findsOneWidget);
    expect(find.textContaining('要重新设置加密'), findsOneWidget);
  });

  group('a file that can only be read', () {
    /// Whether the page says that the file can be imported again. [phone]
    /// is the next one of the same user, and must find it so.
    Future<bool> isWhole(
      WidgetTester tester,
      MockUsirApp core,
      MockPhone phone,
    ) async {
      final says = find.text('这份文件以后只能看，不能导入').evaluate().isEmpty;
      const path = 'backup.usir';
      final task = await core.backup().exportBackup(
        path: path,
        password: password,
        withFiles: true,
      );
      await tester.runAsync(task.wait);
      final origin = phone.originOf(core.phone.files.remove(path)!);
      expect(says, origin == BackupOrigin.own);
      return says;
    }

    testWidgets('comes of an account without its encryption keys', (
      tester,
    ) async {
      final (core, _) = await start(tester, MockPhone.regular());
      expect(await isWhole(tester, core, MockPhone.regular()), isTrue);
      core.phone.updateSecurity(encryption: EncryptionState.notHeld);
      await settle(tester);
      expect(await isWhole(tester, core, MockPhone.regular()), isFalse);
      expect(find.textContaining('还没有账号的加密密钥'), findsOneWidget);
      // A password that gets out opens nothing but the messages.
      expect(find.textContaining('冒充你'), findsNothing);
      expect(find.textContaining('重新设置加密'), findsNothing);

      // Those of a new account come on their own.
      core.phone.updateSecurity(encryption: EncryptionState.settingUp);
      await settle(tester);
      expect(await isWhole(tester, core, MockPhone.regular()), isFalse);
      expect(find.textContaining('等好了再导出'), findsOneWidget);
      core.phone.updateSecurity(encryption: EncryptionState.ready);
      await settle(tester);
      expect(await isWhole(tester, core, MockPhone.regular()), isTrue);
    });

    testWidgets('comes of an account whose keys went with its login', (
      tester,
    ) async {
      for (final (reason, stays) in [
        (SessionReason.loggedOut, false),
        (SessionReason.deviceGone, false),
        (SessionReason.accountStopped, false),
        (SessionReason.accountGone, false),
        (SessionReason.accountDeleted, false),
        (SessionReason.logInAgain, false),
        (SessionReason.accountSuspended, true),
      ]) {
        final (core, _) = await start(tester, MockPhone.regular());
        expect(await isWhole(tester, core, MockPhone.regular()), isTrue);
        // The page may well be open when that happens.
        core.phone.endSession(reason);
        await settle(tester);
        expect(
          await isWhole(tester, core, MockPhone.regular()),
          stays,
          reason: reason.name,
        );
        expect(
          find.textContaining('先登录再导出'),
          stays ? findsNothing : findsOneWidget,
          reason: reason.name,
        );
      }
    });

    testWidgets('comes of a phone that has no key any more', (tester) async {
      Future<void> logOut(MockUsirApp core) =>
          core.auth().logOut(keepMessages: true);
      Future<void> Function(MockUsirApp) end(SessionReason reason) =>
          (core) async => core.phone.endSession(reason);
      for (final (what, takesOver, ends, stays) in [
        ('logged out', false, logOut, false),
        ('replaced', false, end(SessionReason.deviceGone), true),
        ('deleted elsewhere', false, end(SessionReason.accountGone), true),
        ('closed', false, end(SessionReason.accountStopped), true),
        ('suspended', false, end(SessionReason.accountSuspended), true),
        ('took too long', true, end(SessionReason.takeoverEnded), true),
        ('given up', true, logOut, false),
        (
          'unreadable',
          false,
          (MockUsirApp core) async =>
              core.phone.updateSecurity(alerts: [SecurityAlert.keyUnreadable]),
          false,
        ),
      ]) {
        final phone = MockPhone.keyIdentity();
        if (takesOver) {
          final userId = phone.session.value.userId!;
          phone
            ..inUseElsewhere.add(userId)
            ..endSession(SessionReason.deviceGone)
            ..signIn(userId, key: phone.key);
          expect(phone.session.value.phase, SessionPhase.takeoverPending);
        }
        final (core, _) = await start(tester, phone);
        expect(await isWhole(tester, core, MockPhone.keyIdentity()), isTrue);
        await ends(core);
        await settle(tester);
        expect(
          await isWhole(tester, core, MockPhone.keyIdentity()),
          stays,
          reason: what,
        );
        expect(
          find.textContaining('没有账号的密钥，或者读不出来'),
          stays ? findsNothing : findsOneWidget,
          reason: what,
        );
      }
    });
  });

  testWidgets('waits until the key is replaced', (tester) async {
    final (core, _) = await start(
      tester,
      MockPhone.keyIdentity()
        ..updateSecurity(keyReplacement: KeyReplacement.underWay),
    );
    expect(key('newPassword.typed'), findsNothing);
    await tapOn(tester, key('export.replaceKey'));
    expect(find.byType(ReplaceKeyPage), findsOneWidget);
    await goBack(tester);
    core.phone.updateSecurity(keyReplacement: KeyReplacement.none);
    await settle(tester);
    expect(key('newPassword.typed'), findsOneWidget);
  });

  testWidgets('is not lost by accident', (tester) async {
    final (_, system) = await start(tester, MockPhone.regular());
    await typeNewPassword(tester, password);
    await tapOn(tester, key('export.go'));
    system.closesDialog = true;
    await tapOn(tester, key('export.keep'));
    expect(find.text('文件还没有存下来。'), findsOneWidget);

    system
      ..closesDialog = false
      ..fileError = _storageFull;
    await tapOn(tester, key('export.keep'));
    expect(find.textContaining('存储空间不够'), findsOneWidget);

    await goBack(tester);
    await tapOn(tester, refuse);
    expect(key('export.keep'), findsOneWidget);
    expect(system.files, hasLength(1));

    await goBack(tester);
    await tapOn(tester, agree);
    expect(find.byType(ExportBackupPage), findsNothing);
    expect(system.files, isEmpty);
    expect(system.kept, isEmpty);
  });

  testWidgets('can be stopped', (tester) async {
    final (core, system) = await start(tester, MockPhone.regular());
    core.backupApi.holdTasks = true;
    await typeNewPassword(tester, password);
    await tapOn(tester, key('export.go'));
    final task = core.backupApi.transfers.single..report(progressOf(120));
    await settle(tester);
    expect(find.text('120 MB，共 340 MB'), findsOneWidget);
    expect(system.screenStaysOn, isTrue);
    // But not by going back, which would lose it without a word.
    expect(find.byType(BackButton).hitTestable(), findsNothing);
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(key('transfer.stop'), findsOneWidget);

    await tapOn(tester, key('transfer.stop'));
    expect(task.cancelRequested, isTrue);
    task.finish(MockErrors.cancelled);
    await settle(tester);
    expect(canTap(tester, key('export.go')), isTrue);
    expect(system.files, isEmpty);
    expect(system.screenStaysOn, isFalse);
  });

  testWidgets('says why it does not work', (tester) async {
    final (core, system) = await start(tester, MockPhone.regular());
    core.backupApi.holdTasks = true;
    await typeNewPassword(tester, password);
    await tapOn(tester, key('export.go'));
    core.backupApi.transfers.single.finish(MockBackupErrors.noMemory);
    await settle(tester);
    expect(find.textContaining('手机的内存不够用'), findsOneWidget);
    expect(key('export.withoutFiles'), findsNothing);
    expect(system.files, isEmpty);
    // The password is still there.
    await tapOn(tester, key('export.go'));
    expect(core.backupApi.transfers, hasLength(2));
  });

  testWidgets('ends with its page', (tester) async {
    final (core, system) = await start(tester, MockPhone.regular());
    core.backupApi.holdTasks = true;
    await typeNewPassword(tester, password);
    await tapOn(tester, key('export.go'));
    // The app closes every page when the account goes.
    tester.state<NavigatorState>(find.byType(Navigator).last).pop();
    await settle(tester);
    final task = core.backupApi.transfers.single;
    expect(task.cancelRequested, isTrue);
    task.finish();
    await settle(tester);
    expect(system.files, isEmpty);
  });
}
