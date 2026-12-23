// SPDX-License-Identifier: AGPL-3.0-only

// Logging out, with and without the messages on this phone, and deleting
// what is left of an account that is not logged in any more.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/backup/export_backup_page.dart';
import 'package:usir_app/features/me/me_page.dart';
import 'package:usir_app/features/security/account_and_backup_page.dart';
import 'package:usir_app/features/security/log_out_page.dart';
import 'package:usir_app/features/security/remove_account_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart';

MockPhone _regular({RecoveryState recovery = RecoveryState.key}) =>
    MockPhone.regular(recovery: recovery);

MockPhone _keyIdentity() => MockPhone.keyIdentity(key: 1);

/// Opens the whole app on [phone], and in it the page behind [row].
Future<MockUsirApp> _open(
  WidgetTester tester,
  MockPhone phone, [
  String row = 'me.logOut',
]) async {
  final core = MockUsirApp(phone: phone);
  await startApp(tester, core);
  await tapOn(tester, key('tab.me'));
  await tapOn(tester, key(row));
  return core;
}

Future<void> _delete(WidgetTester tester) async {
  await tapOn(tester, key('messages.delete'));
  await tapOn(tester, key('logOut.go'));
}

void main() {
  setUpGoldens();

  pageGolden(
    'log_out',
    core: () => MockUsirApp(phone: _regular()),
    page: () => const LogOutPage(),
  );

  pageGolden(
    'log_out_no_recovery',
    core: () => MockUsirApp(phone: _regular(recovery: RecoveryState.missing)),
    page: () => const LogOutPage(),
  );

  pageGolden(
    'log_out_key',
    core: () => MockUsirApp(phone: _keyIdentity()),
    page: () => const LogOutPage(),
    act: (tester) => tapOn(tester, key('messages.delete')),
  );

  pageGolden(
    'log_out_key_sure',
    core: () => MockUsirApp(phone: _keyIdentity()),
    page: () => const LogOutPage(),
    act: _delete,
  );

  pageGolden(
    'remove_account',
    core: () => MockUsirApp(phone: MockPhone.regular()),
    page: () => const RemoveAccountPage(),
  );

  testWidgets('the messages stay unless the user wants them gone', (
    tester,
  ) async {
    final core = await _open(tester, _regular());
    await tapOn(tester, key('logOut.go'));
    expect(core.session.value.phase, SessionPhase.readOnly);
    expect(core.session.value.reason, SessionReason.loggedOut);
    expect(find.byType(LogOutPage), findsNothing);
    expect(find.byType(HomeTabs), findsOneWidget);
    expect(find.text('已经退出登录'), findsOneWidget);
    // Now there is only what is left to delete.
    expect(key('me.logOut'), findsNothing);
    expect(key('me.delete'), findsNothing);
    expect(key('me.remove'), findsOneWidget);
  });

  testWidgets('they go after one more question', (tester) async {
    final core = await _open(tester, _regular());
    await _delete(tester);
    expect(find.text('退出，并删掉聊天记录？'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(core.session.value.phase, SessionPhase.signedIn);
    expect(find.byType(LogOutPage), findsOneWidget);

    await tapOn(tester, key('logOut.go'));
    await tapOn(tester, agree);
    expect(core.session.value.phase, SessionPhase.signedOut);
    expect(find.byType(LogOutPage), findsNothing);
    expect(find.byType(WelcomePage), findsOneWidget);
  });

  testWidgets('a key identity says first that it has a backup', (tester) async {
    final core = await _open(tester, _keyIdentity());
    expect(find.text('退出以后，密钥不留在这台手机上'), findsOneWidget);
    await tapOn(tester, key('logOut.first'));
    expect(find.byType(AccountAndBackupPage), findsOneWidget);
    await goBack(tester);

    await tapOn(tester, key('logOut.go'));
    expect(find.text('手里有备份吗？'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(core.session.value.phase, SessionPhase.signedIn);
    expect(core.phone.key, isNotNull);

    await tapOn(tester, key('logOut.go'));
    await tapOn(tester, agree);
    expect(core.session.value.phase, SessionPhase.readOnly);
    expect(core.phone.key, isNull);
  });

  testWidgets('the same when it deletes the messages', (tester) async {
    final core = await _open(tester, _keyIdentity());
    await _delete(tester);
    expect(find.textContaining('也没有密钥文件的话'), findsOneWidget);
    await tapOn(tester, agree);
    expect(core.session.value.phase, SessionPhase.signedOut);
    expect(find.byType(WelcomePage), findsOneWidget);
  });

  testWidgets('warns of a missing recovery key, and leads to it', (
    tester,
  ) async {
    await _open(tester, _regular(recovery: RecoveryState.missing));
    expect(find.text('没有恢复密钥'), findsOneWidget);
    await tapOn(tester, key('logOut.first'));
    expect(find.byType(AccountAndBackupPage), findsOneWidget);
  });

  testWidgets('says nothing of it to those who have one', (tester) async {
    await _open(tester, _regular());
    expect(key('logOut.first'), findsNothing);
  });

  testWidgets('a backup file comes before that', (tester) async {
    for (final (phone, text) in [
      (_regular(), '以后换手机也找得回来'),
      (_keyIdentity(), '退出以后再导出的文件只能看'),
    ]) {
      await _open(tester, phone);
      expect(find.textContaining(text), findsOneWidget);
      await tapOn(tester, key('backup.first'));
      expect(find.byType(ExportBackupPage), findsOneWidget);
    }
    await _open(
      tester,
      _regular()..endSession(SessionReason.accountDeleted),
      'me.remove',
    );
    await tapOn(tester, key('backup.first'));
    expect(find.byType(ExportBackupPage), findsOneWidget);
  });

  testWidgets('what is left can be deleted at any time later', (tester) async {
    final phone = _regular();
    final core = MockUsirApp(phone: phone);
    await startApp(tester, core);
    phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    await tapOn(tester, key('tab.me'));
    expect(find.byType(MePage), findsOneWidget);
    await tapOn(tester, key('me.remove'));
    await tapOn(tester, key('remove.go'));
    expect(core.session.value.phase, SessionPhase.signedOut);
    expect(find.byType(WelcomePage), findsOneWidget);
  });
}
