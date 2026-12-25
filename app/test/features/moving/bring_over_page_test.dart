// SPDX-License-Identifier: AGPL-3.0-only

// How the messages of the account come to a new phone.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/backup/opened_backup.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/features/recovery/reset_identity_page.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../backup/pages.dart';
import '../me/pages.dart';
import 'pages.dart';

/// Restores from the server with the recovery key.
Future<void> _restore(WidgetTester tester) async {
  await tapOn(tester, key('moving.server'));
  await tapOn(tester, key('restore.secret'));
  await typeInto(tester, key('restore.field'), recoveryKey);
  await tapOn(tester, key('restore.go'));
  await tapOn(tester, key('restore.done'));
}

void main() {
  setUpGoldens();

  pageGolden(
    'bring_over_takeover',
    core: newPhoneOf,
    page: () => const BringOverPage.takeover(),
    opened: false,
  );

  pageGolden(
    'bring_over_came',
    core: newPhoneOf,
    page: () => const BringOverPage.takeover(),
    opened: false,
    act: _restore,
  );

  pageGolden(
    'bring_over_not_held',
    core: () => newPhoneOf(phase: SessionPhase.signedIn),
    page: () => const BringOverPage(),
  );

  /// The backup file that a key identity has logged in with.
  final account = MockPhone.accountOf(0, 'usir.test');
  Future<OpenedBackup> openBackup(MockUsirApp core) async {
    core.phone.files['/cache/0'] = backupOf(account, key: 0);
    final file = await core.backupApi.openBackup(
      path: '/cache/0',
      password: password,
    );
    final copy = FileCopy(FakeSystem(core), path: '/cache/0');
    final backup = OpenedBackup(file, copy);
    await copy.release();
    return backup;
  }

  group('during a takeover', () {
    Future<MockUsirApp> open(WidgetTester tester, {MockUsirApp? core}) async {
      final now = core ?? newPhoneOf();
      await showCore(tester, now, const BringOverPage.takeover());
      return now;
    }

    testWidgets('ends it without a question once messages are here', (
      tester,
    ) async {
      final core = await open(tester);
      expect(find.text('不带聊天记录，直接开始用'), findsOneWidget);
      await _restore(tester);
      expect(find.textContaining('带过来了'), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('已经带过来')), findsOneWidget);
      await tapOn(tester, find.text('开始使用'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });

    testWidgets('has everything straight from the old phone', (tester) async {
      final core = await open(tester);
      await tapOn(tester, key('moving.phone'));
      core.backupApi.migrations.single
        ..connect()
        ..finish();
      await settle(tester);
      await tapOn(tester, key('migration.done'));
      expect(find.textContaining('带过来了'), findsOneWidget);
      expect(key('moving.startOver'), findsNothing);
      await tapOn(tester, find.text('开始使用'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });

    testWidgets('has everything, whichever way the user comes back', (
      tester,
    ) async {
      final core = await open(tester);
      systemOf(tester).kept['backup.usir'] = backupOf(
        '@umockaccountaaaa:usir.test',
      );
      await tapOn(tester, key('moving.file'));
      await openFile(tester);
      await tapOn(tester, key('backup.import'));
      expect(find.text('导入好了'), findsOneWidget);
      // With the arrow, and not with the button.
      await goBack(tester);
      expect(find.textContaining('带过来了'), findsOneWidget);
      await tapOn(tester, find.text('开始使用'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });

    testWidgets('can do without the pictures that do not fit', (tester) async {
      final core = await open(tester);
      core.backupApi.lacksSpaceForFiles = true;
      systemOf(tester).kept['backup.usir'] = backupOf(
        '@umockaccountaaaa:usir.test',
      );
      await tapOn(tester, key('moving.file'));
      await openFile(tester);
      await tapOn(tester, key('backup.import'));
      await tapOn(tester, key('filesLeft.go'));
      expect(find.textContaining('带过来了'), findsOneWidget);
      // Nobody asks whether to go without the messages.
      await tapOn(tester, find.text('开始使用'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });

    testWidgets('takes more than one way', (tester) async {
      await open(tester);
      systemOf(tester).kept['backup.usir'] = backupOf(
        '@umockaccountaaaa:usir.test',
      );
      await _restore(tester);
      await tapOn(tester, key('moving.file'));
      await openFile(tester);
      await tapOn(tester, key('backup.import'));
      await tapOn(tester, key('backup.done'));
      expect(find.bySemanticsLabel(RegExp('已经带过来')), findsNWidgets(2));
    });

    testWidgets('says what the user leaves behind', (tester) async {
      final core = await open(tester);
      await tapOn(tester, key('moving.start'));
      expect(find.textContaining('不能再直接带到这台手机上'), findsOneWidget);
      expect(find.textContaining('私聊也不行'), findsOneWidget);
      await tapOn(tester, refuse);

      // A key identity has them all the same.
      await open(
        tester,
        core: MockUsirApp(
          phone: MockPhone.keyIdentity(phase: SessionPhase.takeoverPending),
        ),
      );
      expect(key('moving.startOver'), findsNothing);
      await tapOn(tester, key('moving.start'));
      expect(find.textContaining('不能再直接带到这台手机上'), findsOneWidget);
      expect(find.textContaining('私聊也不行'), findsNothing);
      expect(core.session.value.phase, SessionPhase.takeoverPending);
    });

    testWidgets('asks before what has come over goes again', (tester) async {
      final core = await open(tester);
      await _restore(tester);
      await tapOn(tester, key('moving.giveUp'));
      expect(find.textContaining('刚才带过来的会删掉'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(core.session.value.phase, SessionPhase.takeoverPending);
      await tapOn(tester, key('moving.giveUp'));
      await tapOn(tester, agree);
      expect(core.session.value.phase, SessionPhase.signedOut);
    });

    testWidgets('says why it cannot end now', (tester) async {
      final core = await open(tester);
      await _restore(tester);
      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('moving.start'));
      expect(find.textContaining('连不上服务器'), findsOneWidget);
      core.phone.serverError = null;
      await tapOn(tester, key('moving.start'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });

    testWidgets('starts over when nothing else is left', (tester) async {
      final core = await open(tester);
      await tapOn(tester, key('moving.startOver'));
      expect(find.byType(ResetIdentityPage), findsOneWidget);
      await tapOn(tester, key('reset.ownPassword'));
      await typeNewPassword(tester, 'another horse battery');
      await tapOn(tester, key('recovery.set'));
      await tapOn(tester, key('reauth.send'));
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      await tapOn(tester, key('reset.done'));
      expect(hasKeys(core), isTrue);
      // No messages have come over, and there is no more to do.
      expect(find.textContaining('带过来了'), findsNothing);
      await tapOn(tester, find.text('开始使用'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });
  });

  group('after logging in', () {
    var isDone = false;
    setUp(() => isDone = false);
    BringOverPage page({OpenedBackup? backup}) =>
        BringOverPage.back(backup: backup, onDone: () => isDone = true);

    testWidgets('can wait', (tester) async {
      await showCore(tester, newPhoneOf(phase: SessionPhase.signedIn), page());
      await tapOn(tester, find.text('以后再说'));
      expect(find.textContaining('读不了也发不了加密的消息'), findsOneWidget);
      expect(find.textContaining('聊天记录和换手机'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(isDone, isFalse);
      await tapOn(tester, find.text('以后再说'));
      await tapOn(tester, agree);
      expect(isDone, isTrue);
    });

    testWidgets('goes on once messages are here', (tester) async {
      await showCore(tester, newPhoneOf(phase: SessionPhase.signedIn), page());
      await _restore(tester);
      await tapOn(tester, find.text('开始使用'));
      expect(isDone, isTrue);
    });

    testWidgets('has the file that the user came with', (tester) async {
      final core = MockUsirApp(phone: MockPhone.keyIdentity());
      final backup = (await tester.runAsync(() => openBackup(core)))!;
      await showCore(tester, core, page(backup: backup));
      expect(find.text('导入刚才的备份文件'), findsOneWidget);
      expect(find.textContaining('2026年6月20日 09:05'), findsOneWidget);
      await tapOn(tester, key('moving.fileHere'));
      // No password again.
      await tapOn(tester, key('backup.import'));
      await tapOn(tester, key('backup.done'));
      await tapOn(tester, find.text('开始使用'));
      expect(isDone, isTrue);
      expect(core.phone.files, hasLength(1));
      backup.release();
      expect(core.phone.files, isEmpty);
    });
  });

  group('later', () {
    testWidgets('says what the phone lacks', (tester) async {
      final core = newPhoneOf(phase: SessionPhase.signedIn);
      await pumpPage(tester, core, const BringOverPage());
      expect(find.textContaining('没有账号的加密密钥'), findsOneWidget);
      expect(key('moving.startOver'), findsOneWidget);
      // The old phone is logged out by now.
      expect(key('moving.phone'), findsNothing);
      expect(key('moving.done'), findsNothing);
      await _restore(tester);
      expect(find.textContaining('没有账号的加密密钥'), findsNothing);
      expect(key('moving.startOver'), findsNothing);
      await tapOn(tester, key('moving.done'));
      expect(belowPage, findsOneWidget);
    });

    testWidgets('has the ways when it lacks nothing', (tester) async {
      await pumpPage(
        tester,
        MockUsirApp(phone: MockPhone.regular()),
        const BringOverPage(),
      );
      expect(find.text('把以前的聊天记录带到这台手机上。'), findsOneWidget);
      expect(key('moving.file'), findsOneWidget);
      expect(key('moving.server'), findsOneWidget);
      expect(key('moving.startOver'), findsNothing);
    });
  });
}
