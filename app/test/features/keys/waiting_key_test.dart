// SPDX-License-Identifier: AGPL-3.0-only

// On the first page: a key that was made here and is not registered yet, and
// one whose login was not completed.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/keys/key_backup_page.dart';
import 'package:usir_app/features/keys/key_register_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart';
import 'pages.dart';

MockUsirApp _withKey({String server = official, bool backedUp = false}) {
  final core = newPhone(
    servers: [
      MockServer(),
      MockServer(name: own),
    ],
  );
  core.authApi.unregistered = MockNewKey(
    phone: core.phone,
    userId: MockPhone.accountOf(3, server),
    key: 3,
    isBackedUp: backedUp,
  );
  return core;
}

/// The account that the server has for the key in these tests.
final _account = MockPhone.accountOf(3, official);

/// A phone that still has the key of [_account] after a login that was not
/// completed. [keys] are the ones that the account has had.
MockUsirApp _withAccount({List<int> keys = const [3]}) {
  final core = newPhone();
  core.phone
    ..serverKeys[_account] = keys
    ..waitingKey = MockNewKey(
      phone: core.phone,
      userId: _account,
      key: 3,
      isRegistered: true,
    );
  return core;
}

void main() {
  setUpGoldens();

  pageGolden(
    'waiting_key',
    opened: false,
    core: _withKey,
    page: () => WelcomePage(onLoggedIn: (_) {}),
  );

  pageGolden(
    'waiting_key_unreadable',
    opened: false,
    core: () =>
        newPhone()
          ..authApi.storedKeyError = MockSecurityErrors.keyIdentityUnreadable,
    page: () => WelcomePage(onLoggedIn: (_) {}),
  );

  pageGolden(
    'waiting_key_registered',
    opened: false,
    core: _withAccount,
    page: () =>
        WelcomePage(reason: SessionReason.takeoverEnded, onLoggedIn: (_) {}),
  );

  testWidgets('goes on with the backup, on the server of the key', (
    tester,
  ) async {
    final core = _withKey(server: own);
    await startApp(tester, core);
    expect(find.textContaining('要注册到 $own'), findsOneWidget);
    // Nothing else can be done with a key as long as this one waits.
    expect(key('welcome.key'), findsNothing);
    expect(key('welcome.email'), findsOneWidget);

    await tapOn(tester, key('waitingKey.go'));
    expect(find.byType(KeyBackupPage), findsOneWidget);
    await tapOn(tester, key('keys.words'));
    await answerQuiz(tester, core);
    await tapOn(tester, key('keys.register'));
    expect(core.session.value.phase, SessionPhase.signedIn);
    expect(core.session.value.userId, endsWith(':$own'));
  });

  testWidgets('goes on with registering once the backup was checked', (
    tester,
  ) async {
    final core = _withKey(backedUp: true);
    await startApp(tester, core);
    await tapOn(tester, key('waitingKey.go'));
    expect(find.byType(KeyRegisterPage), findsOneWidget);
    await tapOn(tester, key('keys.register'));
    expect(core.session.value.phase, SessionPhase.signedIn);
  });

  testWidgets('comes up when the user leaves before the end', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    expect(key('waitingKey.go'), findsNothing);
    await makeKey(tester);
    await goBack(tester);
    expect(key('waitingKey.go'), findsOneWidget);
    expect(key('welcome.key'), findsNothing);
  });

  testWidgets('is deleted once the user is sure', (tester) async {
    final core = _withKey();
    await startApp(tester, core);
    await tapOn(tester, key('waitingKey.drop'));
    await tapOn(tester, find.text('取消'));
    expect(core.authApi.unregistered, isNotNull);

    await tapOn(tester, key('waitingKey.drop'));
    await tapOn(tester, key('dialog.confirm'));
    expect(core.authApi.unregistered, isNull);
    expect(key('waitingKey.drop'), findsNothing);
    expect(key('welcome.key'), findsOneWidget);
  });

  testWidgets('says why it cannot go on', (tester) async {
    final core = _withKey();
    await startApp(tester, core);
    core.phone.serverError = MockErrors.offline;
    await tapOn(tester, key('waitingKey.go'));
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    expect(find.byType(KeyBackupPage), findsNothing);

    core.phone.serverError = null;
    await tapOn(tester, key('waitingKey.go'));
    expect(find.byType(KeyBackupPage), findsOneWidget);
  });

  group('of an account that is there already', () {
    testWidgets('logs in without another word', (tester) async {
      final core = _withAccount();
      // It is about new accounts.
      core.phone.server(official).inviteCodes = {'U7K2'};
      await startApp(tester, core);
      expect(find.textContaining('账号在 $official 上'), findsOneWidget);
      expect(key('welcome.key'), findsNothing);

      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('waitingKey.go'));
      expect(find.textContaining('连不上服务器'), findsOneWidget);

      core.phone.serverError = null;
      await tapOn(tester, key('waitingKey.go'));
      expect(core.session.value.phase, SessionPhase.signedIn);
      expect(core.session.value.userId, _account);
      // It may have messages elsewhere.
      expect(find.byType(BringOverPage), findsOneWidget);
    });

    testWidgets('stays when the login ends on its own', (tester) async {
      final core = newPhone();
      core.phone
        ..serverKeys[_account] = [3]
        ..inUseElsewhere.add(_account);
      await startApp(tester, core);
      await tapOn(tester, key('welcome.key'));
      await tapOn(tester, key('keys.logIn'));
      await typeInto(tester, key('keys.mnemonic'), MockMnemonics.text(3));
      await tapOn(tester, key('keys.logInWithWords'));
      expect(core.session.value.phase, SessionPhase.takeoverPending);
      // The other phone has stopped it, or it took too long.
      core.phone.endSession(SessionReason.takeoverEnded);
      await settle(tester);
      expect(find.textContaining('账号还在原来的手机上'), findsOneWidget);
      expect(find.text('账号的密钥还在这台手机上'), findsOneWidget);

      await tapOn(tester, key('waitingKey.go'));
      expect(core.session.value.phase, SessionPhase.takeoverPending);
      expect(find.byType(BringOverPage), findsOneWidget);
    });

    testWidgets('is no longer its key', (tester) async {
      final core = _withAccount(keys: [3, 4]);
      await startApp(tester, core);
      await tapOn(tester, key('waitingKey.go'));
      expect(find.textContaining('手机上的这一把已经作废'), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.signedOut);
    });

    testWidgets('may be the only one when it is deleted', (tester) async {
      final core = _withAccount();
      await startApp(tester, core);
      await tapOn(tester, key('waitingKey.drop'));
      expect(find.textContaining('这台手机可能是唯一有这把密钥的'), findsOneWidget);
      await tapOn(tester, key('dialog.confirm'));
      expect(core.phone.waitingKey, isNull);
      expect(key('waitingKey.drop'), findsNothing);
      expect(key('welcome.key'), findsOneWidget);
    });
  });

  testWidgets('comes before a login with another one', (tester) async {
    for (final core in [_withKey(), _withAccount()]) {
      final another = MockPhone.accountOf(5, official);
      core.phone.serverKeys[another] = [5];
      await startApp(tester, core);
      systemOf(tester).kept['key.usir'] = MockBackup(
        userId: another,
        password: 'correct horse battery',
        key: 5,
        keyFile: true,
      );
      await tapOn(tester, key('welcome.backup'));
      await tapOn(tester, key('file.pick'));
      await typeInto(tester, key('file.password'), 'correct horse battery');
      await tapOn(tester, key('file.open'));
      await tapOn(tester, key('backup.logIn'));
      await tapOn(tester, key('keyFile.logIn'));
      expect(find.textContaining('手机上还有一把密钥等着处理'), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.signedOut);
    }
  });

  testWidgets('a key that cannot be read can only be deleted', (tester) async {
    final core = newPhone()
      ..authApi.storedKeyError = MockSecurityErrors.keyIdentityUnreadable;
    await startApp(tester, core);
    expect(key('waitingKey.go'), findsNothing);
    expect(key('welcome.key'), findsNothing);
    await tapOn(tester, key('waitingKey.drop'));
    await tapOn(tester, key('dialog.confirm'));
    expect(key('waitingKey.drop'), findsNothing);
    expect(key('welcome.key'), findsOneWidget);
  });

  testWidgets('the key of a newer app stays', (tester) async {
    final core = newPhone()
      ..authApi.storedKeyError = MockSecurityErrors.keyIdentityNewer;
    await startApp(tester, core);
    expect(find.textContaining('请先更新 App'), findsOneWidget);
    expect(key('waitingKey.go'), findsNothing);
    expect(key('waitingKey.drop'), findsNothing);
    expect(key('welcome.key'), findsNothing);
  });
}
