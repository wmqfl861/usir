// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/account_banner.dart';
import 'package:usir_app/features/account/repair_page.dart';
import 'package:usir_app/features/keys/replace_key_page.dart';
import 'package:usir_app/features/me/notifications_page.dart';
import 'package:usir_app/features/me/privacy_page.dart';
import 'package:usir_app/features/me/storage_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/features/security/account_and_backup_page.dart';
import 'package:usir_app/features/security/alert_page.dart';
import 'package:usir_app/features/updates/update_page.dart';
import 'package:usir_app/platform/push.dart';
import 'package:usir_app/shell/connection_watch.dart';

import '../../support/fake_push.dart';
import '../../support/fake_updates.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

final _connection = key('banner.connection');

const _damaged = ArchiveState(damaged: true);
const _repaired = ArchiveState(
  damaged: false,
  lost: ArchiveLosses(messages: 2, settings: false),
);

Widget _page({bool onFirstTab = false}) => UsirPage(
  title: '标题 Title',
  banner: AccountBanner(onFirstTab: onFirstTab),
  children: const [NoticeCard(text: '页面 Page')],
);

void main() {
  setUpGoldens();

  for (final (name, connection) in [
    ('banner_no_network', Connection.noNetwork),
    ('banner_server_silent', Connection.serverUnreachable),
    ('banner_connecting', Connection.connecting),
    ('banner_storage_full', Connection.storageFull),
  ]) {
    pageGolden(
      name,
      core: () =>
          MockUsirApp(phone: MockPhone.regular())
            ..connectionNow.value = connection,
      page: _page,
      act: (tester) => tester.pump(ConnectionWatch.patience),
    );
  }

  pageGolden(
    'banner_key_replacement',
    core: () {
      final phone = MockPhone.keyIdentity()
        ..updateSecurity(keyReplacement: KeyReplacement.underWay);
      return MockUsirApp(phone: phone);
    },
    page: _page,
  );

  pageGolden(
    'banner_new_key',
    core: () {
      final phone = MockPhone.keyIdentity()
        ..updateSecurity(keyReplacement: KeyReplacement.prepared);
      return MockUsirApp(phone: phone);
    },
    page: _page,
  );

  pageGolden(
    'banner_not_held',
    core: () => MockUsirApp(
      phone: MockPhone.regular(encryption: EncryptionState.notHeld),
    ),
    page: _page,
  );

  for (final (name, archive) in [
    ('banner_damaged', _damaged),
    ('banner_repaired', _repaired),
  ]) {
    pageGolden(
      name,
      core: () =>
          MockUsirApp(phone: MockPhone.regular()..archive.value = archive),
      page: _page,
    );
  }

  for (final (name, alert) in [
    ('banner_alert', SecurityAlert.identityReplaced),
    ('banner_alert_info', SecurityAlert.updateNeeded),
    ('banner_no_recovery', SecurityAlert.recoveryMissing),
  ]) {
    pageGolden(
      name,
      core: () => MockUsirApp(
        phone: MockPhone.regular()..updateSecurity(alerts: [alert]),
      ),
      page: _page,
    );
  }

  for (final (name, mandatory) in [
    ('banner_update', false),
    ('banner_too_old', true),
  ]) {
    pageGolden(
      name,
      updates: () => FakeUpdates(newerVersion(mandatory: mandatory)),
      page: () => _page(onFirstTab: true),
    );
  }

  Future<MockUsirApp> start(WidgetTester tester, [MockPhone? phone]) async {
    final core = MockUsirApp(phone: phone ?? MockPhone.regular());
    await startApp(tester, core);
    await tapOn(tester, key('tab.me'));
    expect(_connection, findsNothing);
    return core;
  }

  /// Tells the app that the connection is [now].
  Future<void> become(
    WidgetTester tester,
    MockUsirApp core,
    Connection now,
  ) async {
    core.connectionNow.value = now;
    await tester.pump();
    await tester.pump();
  }

  testWidgets('says nothing about a gap that is over at once', (tester) async {
    final core = await start(tester);
    for (var i = 0; i < 3; i++) {
      await become(tester, core, Connection.connecting);
      await tester.pump(ConnectionWatch.patience ~/ 2);
      expect(_connection, findsNothing);
      await become(tester, core, Connection.connected);
      await tester.pump(ConnectionWatch.patience);
      expect(_connection, findsNothing);
    }
  });

  testWidgets('says what a longer gap comes from, until it is over', (
    tester,
  ) async {
    final core = await start(tester);
    await become(tester, core, Connection.connecting);
    await tester.pump(ConnectionWatch.patience ~/ 2);
    // It is one gap, whatever comes in the way.
    await become(tester, core, Connection.noNetwork);
    expect(_connection, findsNothing);
    await tester.pump(ConnectionWatch.patience ~/ 2);
    expect(find.text('没有网络，连上以后自动收发消息'), findsOneWidget);

    await become(tester, core, Connection.connecting);
    expect(find.text('正在连接服务器'), findsOneWidget);
    await become(tester, core, Connection.serverUnreachable);
    expect(find.text('连不上你的服务器，正在重试'), findsOneWidget);
    await become(tester, core, Connection.wrongDate);
    expect(find.text('连不上你的服务器，请看看手机的日期对不对'), findsOneWidget);

    // A page that opens now says it from the start.
    await tapOn(tester, key('me.privacy'));
    expect(find.byType(PrivacyPage), findsOneWidget);
    expect(_connection, findsOneWidget);
    await goBack(tester);

    await become(tester, core, Connection.connected);
    expect(_connection, findsNothing);
  });

  testWidgets('leads to where the user can make room on a full phone', (
    tester,
  ) async {
    final core = await start(tester);
    await become(tester, core, Connection.storageFull);
    await tester.pump(ConnectionWatch.patience);
    expect(find.text('手机的存储空间不够了，收不到新消息'), findsOneWidget);
    await tapOn(tester, _connection);
    expect(find.byType(StoragePage), findsOneWidget);
    expect(key('storage.full'), findsOneWidget);

    await become(tester, core, Connection.connected);
    expect(key('storage.full'), findsNothing);
    await goBack(tester);
    expect(_connection, findsNothing);
  });

  testWidgets('says nothing where nobody waits for messages', (tester) async {
    final core = await start(tester);
    await become(tester, core, Connection.idle);
    await tester.pump(ConnectionWatch.patience);
    expect(_connection, findsNothing);
  });

  testWidgets('says first that the account can only be read', (tester) async {
    final core = await start(tester);
    await become(tester, core, Connection.noNetwork);
    await tester.pump(ConnectionWatch.patience);
    core.phone.endSession(SessionReason.accountSuspended);
    await settle(tester);
    expect(key('banner.readOnly'), findsOneWidget);
    expect(_connection, findsNothing);
  });

  testWidgets('says that the key is being replaced, and leads on', (
    tester,
  ) async {
    final core = await start(tester);
    final replacement = key('banner.keyReplacement');
    core.phone.updateSecurity(keyReplacement: KeyReplacement.underWay);
    await become(tester, core, Connection.noNetwork);
    await tester.pump(ConnectionWatch.patience);
    expect(_connection, findsNothing);
    for (final tab in ['messages', 'communities', 'me']) {
      await tapOn(tester, key('tab.$tab'));
      if (tab == 'me') expect(replacement, findsOneWidget);
    }
    await tapOn(tester, replacement);
    expect(find.byType(ReplaceKeyPage), findsOneWidget);
    await goBack(tester);

    // A suspension stops nothing of it: somebody else may have the old key,
    // and the account may be suspended for what they did.
    core.phone.suspend(MockPhone.suspension());
    await settle(tester);
    expect(replacement, findsOneWidget);
    expect(key('banner.readOnly'), findsNothing);

    // Whoever is logged out does not go on with it.
    core.phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(replacement, findsNothing);
    expect(key('banner.readOnly'), findsOneWidget);
  });

  testWidgets('says that a new key waits, and leads on', (tester) async {
    final core = await start(tester, MockPhone.keyIdentity());
    final newKey = key('banner.newKey');
    core.phone.updateSecurity(
      keyReplacement: KeyReplacement.prepared,
      alerts: [SecurityAlert.oldKeyUsed],
    );
    await become(tester, core, Connection.noNetwork);
    await tester.pump(ConnectionWatch.patience);
    // It can wait, and nothing can be done about it without the server.
    expect(newKey, findsNothing);
    expect(key('banner.alert'), findsOneWidget);
    core.phone.settle({SecurityAlert.oldKeyUsed});
    await settle(tester);
    expect(newKey, findsNothing);
    expect(_connection, findsOneWidget);

    await become(tester, core, Connection.connected);
    expect(find.text('新的密钥还没有换上'), findsOneWidget);
    await tapOn(tester, newKey);
    expect(find.byType(ReplaceKeyPage), findsOneWidget);
    await goBack(tester);

    // The page about the account says it by itself.
    await tapOn(tester, key('me.account'));
    expect(newKey, findsNothing);
    expect(find.text('还没换上'), findsOneWidget);
  });

  testWidgets('says what is urgent before that the account is suspended', (
    tester,
  ) async {
    final core = await start(tester);
    final (alert, notHeld, readOnly) = (
      key('banner.alert'),
      key('banner.notHeld'),
      key('banner.readOnly'),
    );
    core.phone
      ..suspend(MockPhone.suspension())
      ..updateSecurity(
        encryption: EncryptionState.notHeld,
        alerts: [SecurityAlert.identityReplaced, SecurityAlert.updateNeeded],
      );
    await settle(tester);
    expect(find.text('账号的加密在别处重新设置过'), findsOneWidget);
    expect(readOnly, findsNothing);

    core.phone.settle({SecurityAlert.identityReplaced});
    await settle(tester);
    expect(notHeld, findsOneWidget);
    expect(readOnly, findsNothing);

    // What is only good to know can wait.
    core.phone.updateSecurity(encryption: EncryptionState.ready);
    await settle(tester);
    expect(alert, findsNothing);
    expect(find.text('账号被暂停了，只能收，不能发'), findsOneWidget);

    // Without a login nothing of that can be done.
    core.phone
      ..updateSecurity(alerts: [SecurityAlert.keyLeaked])
      ..endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(alert, findsNothing);
    expect(find.text('账号不在这台手机上登录了，现在只能看'), findsOneWidget);
  });

  testWidgets('says what happened to the security of the account', (
    tester,
  ) async {
    final core = await start(tester);
    final alert = key('banner.alert');
    // The most urgent one comes first.
    core.phone.updateSecurity(
      alerts: [SecurityAlert.identityReplaced, SecurityAlert.updateNeeded],
    );
    await become(tester, core, Connection.noNetwork);
    await tester.pump(ConnectionWatch.patience);
    expect(find.text('账号的加密在别处重新设置过'), findsOneWidget);
    expect(_connection, findsNothing);
    await tapOn(tester, alert);
    expect(find.byType(AlertPage), findsOneWidget);
    await goBack(tester);

    // What is only good to know can wait.
    core.phone.settle({SecurityAlert.identityReplaced});
    await settle(tester);
    expect(alert, findsNothing);
    expect(_connection, findsOneWidget);
    await become(tester, core, Connection.connected);
    expect(find.text('请更新 App'), findsOneWidget);

    core.phone.updateSecurity(
      alerts: [SecurityAlert.keyLeaked],
      keyReplacement: KeyReplacement.underWay,
    );
    await settle(tester);
    expect(alert, findsNothing);
    expect(key('banner.keyReplacement'), findsOneWidget);
  });

  testWidgets('says that the phone lacks the encryption keys, and leads on', (
    tester,
  ) async {
    final core = await start(tester);
    final notHeld = key('banner.notHeld');
    core.phone.updateSecurity(
      encryption: EncryptionState.notHeld,
      alerts: [SecurityAlert.identityReplaced],
    );
    await become(tester, core, Connection.noNetwork);
    await tester.pump(ConnectionWatch.patience);
    // Somebody else may have done it, which comes first.
    expect(notHeld, findsNothing);
    expect(key('banner.alert'), findsOneWidget);
    core.phone.settle({SecurityAlert.identityReplaced});
    await settle(tester);
    expect(find.text('这台手机还读不了加密的消息'), findsOneWidget);
    expect(_connection, findsNothing);
    await tapOn(tester, notHeld);
    expect(find.byType(BringOverPage), findsOneWidget);
    await goBack(tester);
    core.phone.updateSecurity(encryption: EncryptionState.ready);
    await settle(tester);
    expect(notHeld, findsNothing);
  });

  testWidgets('says that the history is damaged, and leads on', (tester) async {
    final core = await start(tester);
    final damaged = key('banner.damaged');
    core.phone
      ..archive.value = _damaged
      ..updateSecurity(
        encryption: EncryptionState.notHeld,
        alerts: [SecurityAlert.identityReplaced],
      );
    await settle(tester);
    // Somebody else may have done it, which comes first.
    expect(damaged, findsNothing);
    core.phone.settle({SecurityAlert.identityReplaced});
    await settle(tester);
    expect(find.text('聊天记录坏了一部分，可以修复'), findsOneWidget);
    await tapOn(tester, damaged);
    expect(find.byType(RepairPage), findsOneWidget);
    await goBack(tester);

    // Whatever became of the account, that helps what is left of it here.
    core.phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(damaged, findsOneWidget);
  });

  testWidgets('says what a repair has lost once nothing else matters', (
    tester,
  ) async {
    final core = await start(tester);
    final repaired = key('banner.repaired');
    core.phone
      ..archive.value = _repaired
      ..updateSecurity(alerts: [SecurityAlert.updateNeeded]);
    await become(tester, core, Connection.noNetwork);
    await tester.pump(ConnectionWatch.patience);
    expect(repaired, findsNothing);
    expect(_connection, findsOneWidget);
    await become(tester, core, Connection.connected);
    expect(find.text('聊天记录修好了，有的没能找回'), findsOneWidget);
    await tapOn(tester, repaired);
    expect(find.byType(RepairPage), findsOneWidget);
    await goBack(tester);
    expect(repaired, findsNothing);
    expect(key('banner.alert'), findsOneWidget);

    for (final (reason, says) in [
      (SessionReason.loggedOut, true),
      // That may have been lost with the rest.
      (SessionReason.logInAgain, false),
    ]) {
      core.phone
        ..archive.value = _repaired
        ..endSession(reason);
      await settle(tester);
      final readOnly = key('banner.readOnly');
      expect(says ? repaired : readOnly, findsOneWidget, reason: '$reason');
    }
  });

  testWidgets('the page that lists them all does not say one twice', (
    tester,
  ) async {
    final core = await start(tester);
    core.phone.updateSecurity(
      alerts: [SecurityAlert.identityReplaced, SecurityAlert.updateNeeded],
    );
    await settle(tester);
    await tapOn(tester, key('me.account'));
    expect(find.byType(AccountAndBackupPage), findsOneWidget);
    expect(key('banner.alert'), findsNothing);
    expect(find.text('账号的加密在别处重新设置过'), findsOneWidget);
    expect(find.text('请更新 App'), findsOneWidget);
  });

  testWidgets(
    'says on the first tab that no notifications come, and leads on',
    (tester) async {
      final core = MockUsirApp(phone: MockPhone.regular());
      final push = FakePush();
      await startApp(tester, core, push: push);
      final notices = key('banner.notices');
      for (final (problem, says) in [
        (null, false),
        // The user wants none.
        (NoticeProblem.notAllowed, false),
        (NoticeProblem.noService, true),
        (NoticeProblem.serviceNotSupported, true),
        // The page has told them what to do.
        (NoticeProblem.heldBack, false),
      ]) {
        push.problem.value = problem;
        await settle(tester);
        expect(notices.evaluate().isNotEmpty, says, reason: '$problem');
      }

      push.problem.value = NoticeProblem.noService;
      await settle(tester);
      expect(find.text('App 没有打开时，收不到新消息的提醒'), findsOneWidget);
      for (final tab in ['communities', 'me']) {
        await tapOn(tester, key('tab.$tab'));
        expect(notices, findsNothing, reason: tab);
      }
      await tapOn(tester, key('tab.messages'));

      // Without a network nothing comes at all.
      await become(tester, core, Connection.noNetwork);
      await tester.pump(ConnectionWatch.patience);
      expect(notices, findsNothing);
      expect(_connection, findsOneWidget);
      await become(tester, core, Connection.connected);

      await tapOn(tester, notices);
      expect(find.byType(NotificationsPage), findsOneWidget);
      await tapOn(tester, key('notifications.useOwn'));
      await goBack(tester);
      expect(notices, findsNothing);
    },
  );

  testWidgets('says on the first tab that there is a newer version, and leads '
      'on', (tester) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    final updates = FakeUpdates();
    await startApp(
      tester,
      core,
      push: FakePush(problem: NoticeProblem.noService),
      updates: updates,
    );
    final update = key('banner.update');
    expect(update, findsNothing);
    expect(key('banner.notices'), findsOneWidget);

    updates.publish(newerVersion());
    await settle(tester);
    expect(find.text('有新版本 1.2.0，可以更新了'), findsOneWidget);
    // One thing after the other.
    expect(key('banner.notices'), findsNothing);
    for (final tab in ['communities', 'me']) {
      await tapOn(tester, key('tab.$tab'));
      expect(update, findsNothing, reason: tab);
    }
    await tapOn(tester, key('tab.messages'));
    await become(tester, core, Connection.noNetwork);
    await tester.pump(ConnectionWatch.patience);
    expect(update, findsNothing);
    await become(tester, core, Connection.connected);
    await tapOn(tester, update);
    expect(find.byType(UpdatePage), findsOneWidget);
    await goBack(tester);

    // What the phone cannot have is no news, as long as the app still works.
    updates.publish(newerVersion(needsSdk: 31));
    await settle(tester);
    expect(update, findsNothing);
    expect(key('banner.notices'), findsOneWidget);
    updates.publish(newerVersion(needsSdk: 31, mandatory: true));
    await settle(tester);
    await tapOn(tester, key('updates.goOn'));
    expect(find.text('这个版本太旧了，可能收发不了消息'), findsOneWidget);
  });
}
