// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/archive_unavailable_page.dart';
import 'package:usir_app/features/account/code_page.dart';
import 'package:usir_app/features/account/new_account_page.dart';
import 'package:usir_app/features/account/takeover_page.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../features/account/pages.dart';
import '../support/page_goldens.dart';
import '../support/taps.dart';

const _userId = '@umockaccountaaaa:$official';

/// Logs in, and answers the app only when the test says so, after the
/// session has changed.
class _SlowAnswer extends MockAuthApi {
  final answer = Completer<void>();

  @override
  Future<LoginOutcome> logInWithCode({
    required String code,
    String? loginGuard,
  }) async {
    final outcome = await super.logInWithCode(
      code: code,
      loginGuard: loginGuard,
    );
    await answer.future;
    return outcome;
  }
}

void main() {
  setUpGoldens();

  pageGolden(
    'new_account',
    opened: false,
    page: () => NewAccountPage(onDone: () {}),
  );

  pageGolden('takeover', opened: false, page: () => const TakeoverPage());

  for (final (name, reason) in const [
    ('archive_key_missing', SessionReason.archiveKeyMissing),
    ('archive_too_new', SessionReason.archiveTooNew),
  ]) {
    pageGolden(
      name,
      opened: false,
      page: () => ArchiveUnavailablePage(reason: reason),
    );
  }

  testWidgets('a new account comes first after signing up', (tester) async {
    final auth = _SlowAnswer();
    final core = MockUsirApp(
      phone: MockPhone(servers: [MockServer()]),
      auth: auth,
    );
    await startApp(tester, core);
    await askForCode(tester);
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    // The page of the code is gone before it knows what the login ended
    // with.
    expect(find.byType(CodePage), findsNothing);
    auth.answer.complete();
    await settle(tester);
    expect(find.byType(NewAccountPage), findsOneWidget);
    await tapOn(tester, key('newAccount.go'));
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('pages close when what they are about is over', (tester) async {
    final phone = MockPhone.regular();
    await startApp(tester, MockUsirApp(phone: phone));
    expect(find.byType(HomeTabs), findsOneWidget);
    phone.removeAccount();
    await settle(tester);
    expect(find.byType(WelcomePage), findsOneWidget);
    await tapOn(tester, key('welcome.server'));
    phone.signIn('@umockaccountaaaa:usir.test');
    await settle(tester);
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('an account that cannot be used keeps the tabs', (tester) async {
    final phone = MockPhone.regular();
    await startApp(tester, MockUsirApp(phone: phone));
    phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  group('an account on another phone', () {
    Future<MockUsirApp> logIn(WidgetTester tester) async {
      final core = newPhone(
        servers: [
          MockServer(
            accounts: {
              const LoginIdentity.email(address: address): MockAccount(_userId),
            },
          ),
        ],
      );
      core.phone.inUseElsewhere.add(_userId);
      await startApp(tester, core);
      await askForCode(tester);
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      expect(find.byType(TakeoverPage), findsOneWidget);
      return core;
    }

    testWidgets('comes over without its messages', (tester) async {
      final core = await logIn(tester);
      await tapOn(tester, key('takeover.go'));
      await tapOn(tester, find.text('取消'));
      expect(core.session.value.phase, SessionPhase.takeoverPending);

      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('takeover.go'));
      await tapOn(tester, key('dialog.confirm'));
      expect(find.textContaining('连不上服务器'), findsOneWidget);

      core.phone.serverError = null;
      await tapOn(tester, key('takeover.go'));
      await tapOn(tester, key('dialog.confirm'));
      expect(core.session.value.phase, SessionPhase.signedIn);
      expect(find.byType(HomeTabs), findsOneWidget);
    });

    testWidgets('stays there when the user gives up', (tester) async {
      final core = await logIn(tester);
      await tapOn(tester, key('takeover.stop'));
      expect(core.session.value.phase, SessionPhase.signedOut);
      expect(find.textContaining('账号还在原来的手机上'), findsOneWidget);
    });

    testWidgets('stays there when the login ends otherwise', (tester) async {
      final core = await logIn(tester);
      core.phone.endSession(SessionReason.takeoverEnded);
      await settle(tester);
      expect(find.textContaining('账号还在原来的手机上'), findsOneWidget);
    });
  });

  group('a history that cannot be opened', () {
    Future<MockUsirApp> start(WidgetTester tester, SessionReason reason) async {
      final core = MockUsirApp(phone: MockPhone.regular());
      core.phone.endSession(reason);
      await startApp(tester, core);
      expect(find.byType(ArchiveUnavailablePage), findsOneWidget);
      return core;
    }

    testWidgets('goes only when the user says so', (tester) async {
      final core = await start(tester, SessionReason.archiveDamaged);
      await tapOn(tester, key('archive.startOver'));
      expect(find.textContaining('助记词或者密钥文件'), findsOneWidget);
      await tapOn(tester, find.text('取消'));
      expect(core.session.value.phase, SessionPhase.archiveUnavailable);
      await tapOn(tester, key('archive.startOver'));
      await tapOn(tester, key('dialog.confirm'));
      expect(find.byType(WelcomePage), findsOneWidget);
    });

    testWidgets('of a newer app is not to be deleted', (tester) async {
      await start(tester, SessionReason.archiveTooNew);
      expect(find.textContaining('请更新 App'), findsOneWidget);
      expect(key('archive.startOver'), findsNothing);
    });
  });
}
