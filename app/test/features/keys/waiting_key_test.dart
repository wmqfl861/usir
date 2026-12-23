// SPDX-License-Identifier: AGPL-3.0-only

// On the first page: a key that was made here and is not registered yet.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/keys/key_backup_page.dart';
import 'package:usir_app/features/keys/key_register_page.dart';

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
