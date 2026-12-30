// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/address_page.dart';
import 'package:usir_app/features/account/code_page.dart';
import 'package:usir_app/features/account/forgotten_guard_page.dart';
import 'package:usir_app/features/account/l10n/account_localizations.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/generated/usir_error_codes.g.dart';
import 'package:usir_app/shell/navigation.dart';

import '../../support/clipboard.dart';
import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

const _userId = '@umockaccountaaaa:$official';
const _passphrase = 'correct horse battery';
const _me = LoginIdentity.email(address: address);

/// A page that has sent a code, and whose login fails with [error] first.
Widget _page({Object? error, LoginMethod method = LoginMethod.email}) =>
    Builder(
      builder: (context) {
        final texts = AccountLocalizations.of(context);
        return CodePage(
          method: method,
          address: method == LoginMethod.phone ? '+86 138 0013 8000' : address,
          sent: MockCodeCheck.sent,
          send: () async => MockCodeCheck.sent,
          action: texts.accountLogIn,
          submit: (code, loginGuard) async {
            if (error != null && loginGuard == null) throw error;
            if (loginGuard != null) {
              throw MockLoginErrors.guardInvalid(const Duration(minutes: 1));
            }
          },
          onGuardForgotten: () {},
        );
      },
    );

Future<void> _typeCode(
  WidgetTester tester, [
  String code = MockCodeCheck.code,
]) => typeInto(tester, key('code.field'), code);

/// A phone without an account, and the official server, which has [account]
/// for the address of these tests.
MockUsirApp _withAccount(MockAccount account) => newPhone(
  servers: [
    MockServer(accounts: {_me: account}),
  ],
);

void main() {
  setUpGoldens();

  pageGolden('code', page: _page);

  pageGolden(
    'code_wrong',
    page: () =>
        _page(error: MockLoginErrors.codeInvalid, method: LoginMethod.phone),
    act: _typeCode,
  );

  pageGolden(
    'code_guard',
    page: () => _page(error: MockLoginErrors.guardRequired),
    act: (tester) async {
      await _typeCode(tester);
      await typeInto(tester, key('code.guard'), 'wrong');
      await tapOn(tester, key('code.go'));
    },
  );

  testWidgets('logs in once the code has all its digits', (tester) async {
    final core = _withAccount(MockAccount(_userId));
    await startApp(tester, core);
    await askForCode(tester);
    await _typeCode(tester, '24681');
    expect(canTap(tester, key('code.go')), isFalse);
    await _typeCode(tester);
    expect(core.session.value.userId, _userId);
    // Into the account that was there, and so to what it had before.
    expect(find.byType(BringOverPage), findsOneWidget);
    expect(find.byType(CodePage), findsNothing);
  });

  testWidgets('a wrong code can be corrected', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    await askForCode(tester);
    await _typeCode(tester, '000000');
    expect(find.textContaining('验证码不对'), findsOneWidget);
    await _typeCode(tester);
    expect(core.session.value.phase, SessionPhase.signedIn);
  });

  testWidgets('says how many tries are left where the server does', (
    tester,
  ) async {
    await pumpPage(
      tester,
      MockUsirApp(),
      _page(
        error: const UsirError(
          kind: ErrorKind.invalidInput,
          code: UsirErrorCodes.authCodeInvalid,
          message: 'the code is wrong',
          params: ErrorParams(attemptsLeft: 2),
        ),
      ),
    );
    await _typeCode(tester);
    expect(find.text('验证码不对，还能再试 2 次'), findsOneWidget);
  });

  testWidgets('after too many wrong ones there has to be another', (
    tester,
  ) async {
    final core = newPhone();
    await startApp(tester, core);
    await askForCode(tester);
    for (var i = 0; i < MockCodeCheck.tries; i++) {
      await _typeCode(tester, '00000$i');
    }
    expect(find.textContaining('这个验证码不能用了'), findsOneWidget);
    expect(canTap(tester, key('code.resend')), isFalse);
  });

  testWidgets('another code can be sent after a while', (tester) async {
    var now = pictureTime;
    await withClock(Clock(() => now), () async {
      final core = newPhone();
      await startApp(tester, core);
      await askForCode(tester);
      now = now.add(const Duration(seconds: 59));
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('1 秒后可以重新发送'), findsOneWidget);
      now = now.add(const Duration(seconds: 1));
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('重新发送'), findsOneWidget);

      core.authApi.codeError = MockLoginErrors.deliveryFailed;
      await tapOn(tester, key('code.resend'));
      expect(find.textContaining('验证码没有发出去'), findsOneWidget);

      core.authApi.codeError = null;
      await _typeCode(tester, '123');
      await tapOn(tester, key('code.resend'));
      expect(core.authApi.codesSent, hasLength(2));
      expect(find.textContaining('验证码没有发出去'), findsNothing);
      expect(find.text('123'), findsNothing);
      // And then again after a while.
      expect(find.text('60 秒后可以重新发送'), findsOneWidget);
      await tester.pumpAndSettle();
    });
  });

  group('the login passphrase', () {
    Future<MockUsirApp> start(WidgetTester tester) async {
      final core = _withAccount(MockAccount(_userId, loginGuard: _passphrase));
      await startApp(tester, core);
      await askForCode(tester);
      await _typeCode(tester);
      expect(find.text('输入登录保护口令'), findsOneWidget);
      expect(find.textContaining('口令不对'), findsNothing);
      expect(canTap(tester, key('code.go')), isFalse);
      return core;
    }

    Future<void> give(WidgetTester tester, String passphrase) async {
      await typeInto(tester, key('code.guard'), passphrase);
      await tapOn(tester, key('code.go'));
    }

    testWidgets('goes along with the same code', (tester) async {
      final core = await start(tester);
      await give(tester, 'battery horse correct');
      expect(find.text('口令不对，请再输一次'), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.signedOut);
      await give(tester, _passphrase);
      expect(core.session.value.userId, _userId);
      expect(core.authApi.codesSent, hasLength(1));
    });

    testWidgets('cannot be guessed on and on', (tester) async {
      final core = await start(tester);
      for (var i = 0; i < 5; i++) {
        await give(tester, 'guess $i');
      }
      expect(find.textContaining('请 60 秒后再试'), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.signedOut);
    });

    testWidgets('when forgotten has two ways out', (tester) async {
      await start(tester);
      await tapOn(tester, key('code.guardForgotten'));
      expect(find.textContaining('联系 $official 的运营者'), findsOneWidget);
      expect(find.textContaining('收一次验证码'), findsOneWidget);
      await tapOn(tester, key('forgottenGuard.help'));
      expect(systemOf(tester).opened, [
        'https://${UsirConstants.websiteDomain}/help',
      ]);
      // The code still counts for whoever comes back.
      await goBack(tester);
      await give(tester, _passphrase);
      expect(find.byType(CodePage), findsNothing);
    });

    testWidgets('when forgotten says how to reach the operator', (
      tester,
    ) async {
      final server = MockServer(name: own, contact: ownContact);
      await startApp(tester, newPhone(servers: [server]));
      final app = tester.element(find.byType(WelcomePage));
      Future<void> open() async {
        unawaited(openPage<void>(app, const ForgottenGuardPage(server: own)));
        await settle(tester);
      }

      await open();
      expect(find.textContaining('联系 $own 的运营者'), findsOneWidget);
      expect(key('forgottenGuard.help'), findsNothing);
      final copied = watchClipboard(tester);
      await tapOn(tester, find.text('help@example.org'));
      expect(copied, ['help@example.org']);
      await goBack(tester);

      // It asks the server, which may not answer.
      server.error = MockErrors.offline;
      await open();
      expect(find.text('help@example.org'), findsNothing);
      server.error = null;
      await tapOn(tester, key('forgottenGuard.retry'));
      expect(find.text('help@example.org'), findsOneWidget);
      await goBack(tester);

      server.update(contact: MockServer.noContact);
      await open();
      expect(find.textContaining('运营者没有留下联系方式'), findsOneWidget);
    });
  });

  group('says why there is no new account', () {
    Future<void> logIn(WidgetTester tester, MockServer server) async {
      await startApp(tester, newPhone(servers: [server]));
      await askForCode(tester);
      await _typeCode(tester);
      expect(find.byType(CodePage), findsOneWidget);
    }

    testWidgets('without an invite code', (tester) async {
      await logIn(tester, MockServer(inviteCodes: {'summer'}));
      expect(find.textContaining('注册新账号要邀请码'), findsOneWidget);
      await goBack(tester);
      expect(find.byType(AddressPage), findsOneWidget);
    });

    testWidgets('where nobody can sign up', (tester) async {
      await logIn(tester, MockServer(signUpMethods: const []));
      expect(find.textContaining('这个邮箱在这台服务器上没有账号'), findsOneWidget);
    });
  });

  testWidgets('a deleted account does not come back', (tester) async {
    final core = _withAccount(MockAccount(_userId));
    core.phone.deactivated.add(_userId);
    await startApp(tester, core);
    await askForCode(tester);
    await _typeCode(tester);
    expect(find.textContaining('已经注销，或者被服务器的运营者停用了'), findsOneWidget);
  });

  testWidgets('without a network the same code goes again', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    await askForCode(tester);
    core.phone.serverError = MockErrors.offline;
    await _typeCode(tester);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    core.phone.serverError = null;
    await tapOn(tester, key('code.go'));
    expect(core.session.value.phase, SessionPhase.signedIn);
  });
}
