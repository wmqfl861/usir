// SPDX-License-Identifier: AGPL-3.0-only

// Getting back what the server still has of the account.

@TestOn('linux')
library;

import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/me/privacy_page.dart';
import 'package:usir_app/features/moving/restore_page.dart';
import 'package:usir_app/features/moving/verify_phones_page.dart';
import 'package:usir_app/features/security/intruder_page.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

/// Goes on to the recovery key or password, and enters [secret].
Future<void> _enter(WidgetTester tester, String secret) async {
  if (key('restore.field').evaluate().isEmpty) {
    await tapOn(tester, key('restore.secret'));
  }
  await typeInto(tester, key('restore.field'), secret);
  await tapOn(tester, key('restore.go'));
}

TaskProgress _progress(int done, {String stage = 'keys'}) => TaskProgress(
  done: BigInt.from(done),
  total: BigInt.from(2400),
  stage: stage,
);

void main() {
  setUpGoldens();

  pageGolden('restore', core: newPhoneOf, page: () => const RestorePage());

  pageGolden(
    'restore_no_recovery',
    core: () => newPhoneOf(recovery: RecoveryState.missing),
    page: () => const RestorePage(),
  );

  pageGolden(
    'restore_secret',
    core: newPhoneOf,
    page: () => const RestorePage(),
    act: (tester) => _enter(tester, recoveryKey.toLowerCase()),
  );

  pageGolden(
    'restore_mismatch',
    core: () =>
        newPhoneOf(recovery: RecoveryState.password)
          ..backupApi.restoreError = MockBackupErrors.crossSigningMismatch,
    page: () => const RestorePage(),
    act: (tester) => _enter(tester, recoveryPassword),
  );

  late MockUsirApp running;
  pageGolden(
    'restore_running',
    core: () =>
        running = MockUsirApp(phone: MockPhone.regular())
          ..backupApi.holdTasks = true,
    page: () => const RestorePage(),
    act: (tester) async {
      await tapOn(tester, key('restore.go'));
      running.backupApi.transfers.single.report(_progress(900));
    },
  );

  pageGolden(
    'restore_done',
    core: () =>
        MockUsirApp(phone: MockPhone.regular())..backupApi.noMessageKeys = true,
    page: () => const RestorePage(),
    act: (tester) => tapOn(tester, key('restore.go')),
  );

  /// Opens the page on [core].
  Future<MockUsirApp> open(WidgetTester tester, MockUsirApp core) async {
    // All of the page at once.
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 1600);
    addTearDown(tester.view.reset);
    await pumpPage(tester, core, const RestorePage());
    return core;
  }

  testWidgets('says what does not come back', (tester) async {
    await open(tester, newPhoneOf());
    expect(find.text('两台手机直接传的消息'), findsOneWidget);
    expect(find.text('放得太久的消息'), findsOneWidget);
    expect(find.text('每条消息是谁写的'), findsOneWidget);
    expect(find.text('当面核对过谁'), findsOneWidget);
    expect(find.text('隐私设置'), findsOneWidget);
  });

  group('with the recovery key', () {
    testWidgets('restores, and closes', (tester) async {
      final core = await open(tester, newPhoneOf());
      final system = systemOf(tester);
      expect(system.screenHidden, isFalse);
      await tapOn(tester, key('restore.secret'));
      expect(find.text('输入恢复密钥'), findsOneWidget);
      expect(find.text('分大小写，空格可以不输'), findsOneWidget);
      expect(system.screenHidden, isTrue);
      expect(canTap(tester, key('restore.go')), isFalse);

      core.backupApi.holdTasks = true;
      await _enter(tester, recoveryKey.replaceAll(' ', ''));
      final task = core.backupApi.transfers.single..report(_progress(900));
      await settle(tester);
      expect(find.text('正在从服务器恢复'), findsOneWidget);
      expect(find.text('正在处理密钥'), findsOneWidget);
      // These are keys, which mean nothing to the user, and no bytes.
      expect(find.textContaining('共'), findsNothing);
      expect(system.screenHidden, isFalse);
      task.finish();
      await settle(tester);

      expect(find.text('恢复好了'), findsOneWidget);
      expect(find.text('以前加密的消息打不开'), findsNothing);
      expect(hasKeys(core), isTrue);
      await tapOn(tester, key('restore.done'));
      expect(belowPage, findsOneWidget);
    });

    testWidgets('says what is wrong with it', (tester) async {
      final core = await open(tester, newPhoneOf());
      await _enter(tester, 'EsMo ckRe');
      expect(find.textContaining('少了几个字符'), findsOneWidget);
      // The rest is still there.
      expect(find.text('EsMo ckRe', skipOffstage: false), findsOneWidget);
      await typeInto(tester, key('restore.field'), recoveryKey.toLowerCase());
      expect(find.textContaining('少了几个字符'), findsNothing);
      await tapOn(tester, key('restore.go'));
      expect(find.textContaining('后来换过恢复密钥'), findsOneWidget);

      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('restore.go'));
      expect(find.textContaining('连不上服务器'), findsOneWidget);
      expect(hasKeys(core), isFalse);
    });

    testWidgets('leads back once the user has stopped it', (tester) async {
      final core = await open(tester, newPhoneOf());
      core.backupApi.holdTasks = true;
      await _enter(tester, recoveryKey);
      // Nobody leaves it by accident.
      await tester.binding.handlePopRoute();
      await settle(tester);
      await tapOn(tester, key('transfer.stop'));
      expect(core.backupApi.transfers.single.cancelRequested, isTrue);
      expect(key('restore.field'), findsNothing);
      expect(key('restore.secret'), findsOneWidget);
      expect(find.byType(ErrorNotice), findsNothing);
    });

    testWidgets('says what the server does not have', (tester) async {
      final core = await open(tester, newPhoneOf());
      for (final (error, text) in [
        (MockBackupErrors.recoveryDisabled, '没有能用的恢复密钥'),
        (MockBackupErrors.recoveryParamsRejected, '没有能用的恢复密钥'),
        (MockBackupErrors.recoveryIncomplete, '服务器上没有账号的加密密钥'),
        (MockBackupErrors.crossSigningMismatch, '服务器上的加密密钥对不上'),
      ]) {
        core.backupApi.restoreError = error;
        await _enter(tester, recoveryKey);
        expect(find.textContaining(text), findsOneWidget, reason: error.code);
      }
      // Somebody may have replaced them.
      await tapOn(tester, key('restore.intruder'));
      expect(find.byType(IntruderPage), findsOneWidget);
    });
  });

  testWidgets('asks for the password that the account has', (tester) async {
    final core = await open(
      tester,
      newPhoneOf(recovery: RecoveryState.password),
    );
    await tapOn(tester, key('restore.secret'));
    expect(find.text('输入恢复密码'), findsOneWidget);
    expect(find.textContaining('不是登录保护口令'), findsOneWidget);
    expect(find.textContaining('分大小写'), findsNothing);
    await _enter(tester, recoveryPassword);
    expect(hasKeys(core), isTrue);
  });

  testWidgets('asks for either when it does not know', (tester) async {
    final core = await open(
      tester,
      newPhoneOf(recovery: RecoveryState.unknown),
    );
    await tapOn(tester, key('restore.secret'));
    expect(find.text('输入恢复密钥或者恢复密码'), findsOneWidget);
    await _enter(tester, recoveryKey);
    expect(hasKeys(core), isTrue);
  });

  group('with the old phone', () {
    testWidgets('restores without the recovery key', (tester) async {
      final core = await open(tester, newPhoneOf());
      await tapOn(tester, key('restore.oldPhone'));
      expect(find.byType(VerifyPhonesPage), findsOneWidget);
      core.securityApi.verifications.single
        ..accept()
        ..confirmOnOther();
      await settle(tester);
      await tapOn(tester, key('verify.same'));
      // It goes on by itself.
      expect(find.byType(VerifyPhonesPage), findsNothing);
      expect(find.text('恢复好了'), findsOneWidget);
      expect(core.backupApi.transfers, hasLength(1));
    });

    testWidgets('does nothing when they did not get through', (tester) async {
      final core = await open(tester, newPhoneOf());
      await tapOn(tester, key('restore.oldPhone'));
      await goBack(tester);
      expect(core.backupApi.transfers, isEmpty);
      expect(key('restore.oldPhone'), findsOneWidget);
    });

    testWidgets('is the only way without a recovery key', (tester) async {
      await open(tester, newPhoneOf(recovery: RecoveryState.missing));
      expect(find.textContaining('只能在旧手机上确认'), findsOneWidget);
      expect(key('restore.oldPhone'), findsOneWidget);
      expect(key('restore.secret'), findsNothing);
      expect(key('restore.go'), findsNothing);
    });

    testWidgets('is no way once that is logged out', (tester) async {
      await open(tester, newPhoneOf(phase: SessionPhase.signedIn));
      expect(key('restore.oldPhone'), findsNothing);
      expect(key('restore.secret'), findsOneWidget);

      await open(
        tester,
        newPhoneOf(
          recovery: RecoveryState.missing,
          phase: SessionPhase.signedIn,
        ),
      );
      expect(find.textContaining('只能用备份文件'), findsOneWidget);
      expect(key('restore.oldPhone'), findsNothing);
    });
  });

  group('a key identity', () {
    testWidgets('needs nothing else', (tester) async {
      final core = await open(
        tester,
        MockUsirApp(phone: MockPhone.keyIdentity()),
      );
      expect(key('restore.oldPhone'), findsNothing);
      expect(key('restore.secret'), findsNothing);
      core.backupApi.noMessageKeys = true;
      await tapOn(tester, key('restore.go'));
      expect(find.text('恢复好了'), findsOneWidget);
      expect(find.text('以前加密的消息打不开'), findsOneWidget);
    });

    testWidgets('can ask the old phone when the server lets it down', (
      tester,
    ) async {
      final core = MockUsirApp(
        phone: MockPhone.keyIdentity(phase: SessionPhase.takeoverPending)
          ..updateSecurity(encryption: EncryptionState.notHeld),
      )..backupApi.restoreError = MockBackupErrors.recoveryIncomplete;
      await open(tester, core);
      expect(key('restore.oldPhone'), findsOneWidget);
      expect(key('restore.secret'), findsNothing);
      await tapOn(tester, key('restore.go'));
      expect(find.textContaining('用旧手机或者备份文件'), findsOneWidget);
    });
  });

  testWidgets('offers the ways once it knows that the phone needs one', (
    tester,
  ) async {
    // It has not reached the server since the user logged in.
    final core = await open(
      tester,
      newPhoneOf()..phone.updateSecurity(encryption: EncryptionState.unknown),
    );
    expect(key('restore.oldPhone'), findsNothing);
    await tapOn(tester, key('restore.go'));
    expect(find.byType(ErrorNotice), findsOneWidget);
    core.phone.updateSecurity(encryption: EncryptionState.notHeld);
    await settle(tester);
    expect(find.byType(ErrorNotice), findsNothing);
    expect(key('restore.go'), findsNothing);
    expect(key('restore.oldPhone'), findsOneWidget);
    expect(key('restore.secret'), findsOneWidget);
  });

  group('afterwards the settings of private chats', () {
    testWidgets('are to be set again', (tester) async {
      await open(tester, MockUsirApp(phone: MockPhone.regular()));
      await tapOn(tester, key('restore.go'));
      expect(find.text('隐私设置没有跟过来'), findsOneWidget);
      // The server has the list of blocked accounts, and its word is not
      // enough.
      expect(find.textContaining('也在那里看一眼“拉黑名单”'), findsOneWidget);
      await tapOn(tester, key('restore.settings'));
      expect(find.byType(PrivacyPage), findsOneWidget);
      await tapOn(tester, key('privacy.hideIp'));
      await goBack(tester);
      expect(find.text('恢复好了'), findsOneWidget);
      expect(key('restore.settings'), findsNothing);
    });

    testWidgets('are there on a phone that had the account', (tester) async {
      final core = MockUsirApp(phone: MockPhone.regular());
      await core.settings().setNeverServer(value: true);
      await open(tester, core);
      await tapOn(tester, key('restore.go'));
      expect(find.text('恢复好了'), findsOneWidget);
      expect(key('restore.settings'), findsNothing);
    });
  });

  testWidgets('says why it did not work, and tries again', (tester) async {
    final core = await open(tester, MockUsirApp(phone: MockPhone.regular()));
    core.backupApi.holdTasks = true;
    await tapOn(tester, key('restore.go'));
    core.backupApi.transfers.single.finish(MockErrors.offline);
    await settle(tester);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    core.backupApi.holdTasks = false;
    await tapOn(tester, key('restore.go'));
    expect(find.text('恢复好了'), findsOneWidget);
  });
}
