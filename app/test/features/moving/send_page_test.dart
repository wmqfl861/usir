// SPDX-License-Identifier: AGPL-3.0-only

// The old phone scans the QR code of the new one and sends it everything.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/moving/migration_page.dart';
import 'package:usir_app/features/moving/send_page.dart';
import 'package:usir_app/shell/code_camera.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/read_aloud.dart';
import '../../support/taps.dart';
import 'pages.dart';

/// The camera sees [code].
Future<void> _scan(WidgetTester tester, [String code = codeOfPhone]) async {
  systemOf(tester).showCode(code);
  await settle(tester);
}

void main() {
  setUpGoldens();

  pageGolden('send', core: oldPhoneOf, page: () => const SendPage());

  pageGolden(
    'send_no_camera',
    core: oldPhoneOf,
    page: () => const SendPage(),
    act: (tester) async => systemOf(tester).camera = CameraState.missing,
  );

  for (final isKeyIdentity in [false, true]) {
    pageGolden(
      'send_ask${isKeyIdentity ? '_key' : ''}',
      core: () => oldPhoneOf(isKeyIdentity: isKeyIdentity),
      page: () => const SendPage(),
      act: _scan,
    );
  }

  Future<FakeSystem> open(WidgetTester tester, MockUsirApp core) async {
    await pumpPage(tester, core, const SendPage());
    return systemOf(tester);
  }

  testWidgets('says what is at stake, and asks for the owner', (tester) async {
    final core = oldPhoneOf();
    final system = await open(tester, core);
    // It says what to do on the other phone, as it stands there.
    expect(find.textContaining('“从旧手机直接传”'), findsOneWidget);
    await _scan(tester);
    expect(find.text('全都传给这台手机？'), findsOneWidget);
    expect(find.text(newPhoneId), findsOneWidget);
    expect(spelledIn(tester, '新手机的编号\n$newPhoneId'), [newPhoneId]);
    expect(find.textContaining('就能看你的全部消息'), findsOneWidget);
    expect(find.textContaining('登录你的账号'), findsNothing);
    // What somebody would tell who wants the user to scan their phone.
    expect(find.textContaining('说是为了“取消登录”也一样'), findsOneWidget);
    expect(system.openedCamera, isNull);

    system.owner = OwnerCheck.closed;
    await tapOn(tester, key('send.go'));
    expect(system.ownerReasons, ['把聊天记录和密钥传到新手机']);
    expect(core.backupApi.migrations, isEmpty);

    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('send.go'));
    expect(find.byType(MigrationPage), findsOneWidget);
    core.backupApi.migrations.single.finish();
    await settle(tester);
    await tapOn(tester, key('migration.done'));
    expect(belowPage, findsOneWidget);
  });

  testWidgets('says that the key of the account goes, too', (tester) async {
    await open(tester, oldPhoneOf(isKeyIdentity: true));
    await _scan(tester);
    expect(find.textContaining('也能登录你的账号'), findsOneWidget);
  });

  testWidgets('sends nothing when the user says no', (tester) async {
    final core = oldPhoneOf();
    final system = await open(tester, core);
    await _scan(tester);
    await tapOn(tester, key('send.cancel'));
    expect(find.byType(SendPage), findsOneWidget);
    expect(system.openedCamera, isNotNull);
    expect(core.backupApi.migrations, isEmpty);
    // The same code counts again.
    await tester.pump(const Duration(seconds: 3));
    await _scan(tester);
    expect(key('send.go'), findsOneWidget);
  });

  testWidgets('scans once more when it did not work', (tester) async {
    final core = oldPhoneOf();
    final system = await open(tester, core);
    await _scan(tester);
    await tapOn(tester, key('send.go'));
    core.backupApi.migrations.single.finish(
      error: MockBackupErrors.migrationNotNearby,
    );
    await settle(tester);
    await tapOn(tester, key('migration.again'));
    expect(system.openedCamera, isNotNull);
    expect(find.byType(MigrationPage), findsNothing);
  });

  testWidgets('says what is wrong with a code, and goes on', (tester) async {
    const others = 'usir://m#1/another-phone';
    const newer = 'usir://m#2/new-phone';
    const user = 'usir://u#somebody';
    final core = oldPhoneOf();
    core.linkErrors
      ..[others] = MockBackupErrors.migrationOtherPhone
      ..[newer] = MockLinkErrors.newerVersion;
    core.links[user] = const LinkTarget.user(
      userId: '@somebody:usir.test',
      serverName: 'usir.test',
      askFirst: false,
    );
    await open(tester, core);
    for (final (code, title) in [
      (others, '这不是正在登录的那台手机'),
      (newer, '两台手机上的 App 版本不一样'),
      // Not whole, somebody's own code, and none of ours.
      ('usir://m#broken', '这不是新手机上的码'),
      (user, '这不是新手机上的码'),
      ('https://example.org', '这不是新手机上的码'),
    ]) {
      await _scan(tester, code);
      expect(find.text(title), findsOneWidget, reason: code);
      expect(key('send.go'), findsNothing);
      await tapOn(tester, key('dialog.ok'));
    }
    // The server has to say which phone is logging in.
    core.phone.serverError = MockErrors.offline;
    await _scan(tester);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));
    core.phone.serverError = null;
    await tester.pump(const Duration(seconds: 3));
    await _scan(tester);
    expect(key('send.go'), findsOneWidget);
  });
}
