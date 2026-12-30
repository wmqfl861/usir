// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/session.dart';
import 'package:usir_app/features/account/new_account_page.dart';
import 'package:usir_app/features/account/service_page.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/shell/home_tabs.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

const _userId = '@umockaccountaaaa:$official';

/// The link that brings the answer of a service, and the one of the user who
/// did not go through with it.
const _answer = 'usir://oidc#state=1&id_token=2';
const _refusal = 'usir://oidc#state=1&error=access_denied';

/// A phone without an account, whose answers from the browser are for the
/// account [email].
MockUsirApp _phone({
  String? email = address,
  List<LoginMethod> signUpMethods = LoginMethod.values,
  Map<LoginIdentity, MockAccount>? accounts,
}) {
  final core = newPhone(
    servers: [MockServer(signUpMethods: signUpMethods, accounts: accounts)],
  );
  core.links[_answer] = LinkTarget.loginCallback(email: email);
  core.linkErrors[_refusal] = MockLoginErrors.serviceFailed;
  return core;
}

/// Goes from the first page to the page for [service].
Future<void> _open(
  WidgetTester tester, [
  LoginService service = LoginService.google,
]) => tapOn(tester, key('welcome.${service.name}'));

/// Starts the login on a phone without a component for it.
Future<void> _openBrowser(
  WidgetTester tester, [
  LoginService service = LoginService.google,
]) async {
  systemOf(tester).components.clear();
  await _open(tester, service);
  await tapOn(tester, key('service.go'));
}

/// The service's answer comes back from the browser.
Future<void> _comeBack(WidgetTester tester, [String link = _answer]) async {
  systemOf(tester).openLink(link);
  await settle(tester);
}

void main() {
  setUpGoldens();

  pageGolden(
    'service',
    core: _phone,
    page: () => WelcomePage(onLoggedIn: (_) {}),
    opened: false,
    act: _open,
  );

  pageGolden(
    'service_invite',
    core: () => newPhone(
      servers: [
        MockServer(inviteCodes: {'U7K2'}),
      ],
    ),
    page: () => WelcomePage(onLoggedIn: (_) {}),
    opened: false,
    act: (tester) async {
      await _open(tester);
      await tapOn(tester, key('service.go'));
    },
  );

  pageGolden(
    'service_browser',
    core: _phone,
    page: () => WelcomePage(onLoggedIn: (_) {}),
    opened: false,
    act: _openBrowser,
  );

  pageGolden(
    'service_answer',
    core: _phone,
    page: () => WelcomePage(onLoggedIn: (_) {}),
    opened: false,
    act: (tester) async {
      await _openBrowser(tester);
      await _comeBack(tester);
    },
  );

  pageGolden(
    'service_answer_unknown',
    core: () => _phone(email: null),
    page: () => WelcomePage(onLoggedIn: (_) {}),
    opened: false,
    act: (tester) async {
      await _openBrowser(tester, LoginService.apple);
      await _comeBack(tester);
    },
  );

  pageGolden(
    'service_refused',
    core: _phone,
    page: () => WelcomePage(onLoggedIn: (_) {}),
    opened: false,
    act: (tester) async {
      await _openBrowser(tester);
      await _comeBack(tester, _refusal);
    },
  );

  pageGolden(
    'service_no_way',
    core: () => _phone()..authApi.servicesWithoutPage.add(LoginService.google),
    page: () => WelcomePage(onLoggedIn: (_) {}),
    opened: false,
    act: _openBrowser,
  );

  group('with the component of the phone', () {
    testWidgets('signs up', (tester) async {
      final core = _phone();
      await startApp(tester, core);
      await _open(tester);
      await tapOn(tester, key('service.go'));
      expect(core.session.value.phase, SessionPhase.signedIn);
      expect(find.byType(NewAccountPage), findsOneWidget);
      expect(systemOf(tester).loginPages, isEmpty);
    });

    testWidgets('logs in to the account that is there', (tester) async {
      final core = _phone(
        accounts: {
          const LoginIdentity.apple(email: address): MockAccount(_userId),
        },
      );
      await startApp(tester, core);
      await _open(tester, LoginService.apple);
      await tapOn(tester, key('service.go'));
      expect(core.session.value.userId, _userId);
      expect(find.byType(BringOverPage), findsOneWidget);
    });

    testWidgets('can be opened again after it was closed', (tester) async {
      final core = _phone();
      await startApp(tester, core);
      final system = systemOf(tester)..serviceAccount = null;
      await _open(tester);
      await tapOn(tester, key('service.go'));
      expect(core.session.value.phase, SessionPhase.signedOut);
      system.serviceAccount = address;
      await tapOn(tester, key('service.go'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });
  });

  group('without one', () {
    testWidgets('logs in on the page of the service', (tester) async {
      final core = _phone();
      await startApp(tester, core);
      await _openBrowser(tester);
      expect(systemOf(tester).loginPages, ['https://login.example/google']);

      await _comeBack(tester);
      // Somebody could have put another answer in its place: the user says
      // whether it is theirs before anything happens.
      expect(find.text(address), findsOneWidget);
      expect(find.text(official), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.signedOut);

      await tapOn(tester, key('service.logIn'));
      expect(core.session.value.phase, SessionPhase.signedIn);
      expect(find.byType(NewAccountPage), findsOneWidget);
    });

    testWidgets('the page can be opened once more', (tester) async {
      await startApp(tester, _phone());
      await _openBrowser(tester);
      await tapOn(tester, key('service.openAgain'));
      expect(systemOf(tester).loginPages, hasLength(2));
      await _comeBack(tester);
      expect(key('service.logIn'), findsOneWidget);
    });

    testWidgets('goes no further with the account of somebody else', (
      tester,
    ) async {
      final core = _phone(email: 'other@example.org');
      await startApp(tester, core);
      await _openBrowser(tester);
      await _comeBack(tester);
      await tapOn(tester, key('service.notMine'));
      expect(core.session.value.phase, SessionPhase.signedOut);
      expect(find.text('other@example.org'), findsNothing);
      expect(key('service.go'), findsOneWidget);
    });

    testWidgets('starts again when the service did not let the user in', (
      tester,
    ) async {
      final core = _phone();
      await startApp(tester, core);
      await _openBrowser(tester);
      await _comeBack(tester, _refusal);
      expect(find.textContaining('Google 没有让你登录'), findsOneWidget);
      await tapOn(tester, key('service.go'));
      expect(find.textContaining('Google 没有让你登录'), findsNothing);
      await _comeBack(tester);
      await tapOn(tester, key('service.logIn'));
      expect(core.session.value.phase, SessionPhase.signedIn);
    });

    testWidgets('says to use another way when there is no page', (
      tester,
    ) async {
      final core = _phone()
        ..authApi.servicesWithoutPage.add(LoginService.apple);
      await startApp(tester, core);
      await _openBrowser(tester, LoginService.apple);
      expect(find.textContaining('用不了 Apple 登录'), findsOneWidget);
      expect(systemOf(tester).loginPages, isEmpty);
      await tapOn(tester, key('service.otherWay'));
      expect(find.byType(WelcomePage), findsOneWidget);
      expect(find.byType(ServicePage), findsNothing);
    });

    testWidgets('and when there is no browser', (tester) async {
      await startApp(tester, _phone());
      systemOf(tester).hasBrowser = false;
      await _openBrowser(tester);
      expect(find.textContaining('用不了 Google 登录'), findsOneWidget);
    });

    testWidgets('waits no longer once the user wants another way', (
      tester,
    ) async {
      final core = _phone();
      await startApp(tester, core);
      await _openBrowser(tester);
      await tapOn(tester, key('service.otherWay'));
      expect(find.byType(ServicePage), findsNothing);
      await _comeBack(tester);
      expect(find.byType(WelcomePage), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.signedOut);
    });

    testWidgets('an answer that no login waits for changes nothing', (
      tester,
    ) async {
      final core = _phone();
      await startApp(tester, core);
      await _comeBack(tester);
      await _comeBack(tester, _refusal);
      expect(find.byType(WelcomePage), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.signedOut);
    });
  });

  group('when the app is closed while the user is there', () {
    /// The user is at the service. The system ends the app, and [link] starts
    /// it once more, or else they do.
    Future<void> startAgain(
      WidgetTester tester,
      MockUsirApp core, {
      String? link,
    }) async {
      final system = systemOf(tester);
      expect(key('service.openAgain'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
      if (link != null) system.openLink(link);
      await startApp(tester, core, system: system);
    }

    /// The same from the first page on.
    Future<void> comeBack(
      WidgetTester tester,
      MockUsirApp core, {
      String? link,
    }) async {
      await startApp(tester, core);
      await withClock(Clock.fixed(pictureTime), () => _openBrowser(tester));
      await startAgain(tester, core, link: link);
    }

    testWidgets('the answer starts it', (tester) async {
      final core = _phone();
      await comeBack(tester, core, link: _answer);
      expect(find.text(address), findsOneWidget);
      expect(find.text(official), findsOneWidget);
      expect(core.session.value.phase, SessionPhase.signedOut);
      await tapOn(tester, key('service.logIn'));
      expect(find.byType(NewAccountPage), findsOneWidget);
    });

    testWidgets('it still waits for the answer', (tester) async {
      await comeBack(tester, _phone());
      expect(find.textContaining('请在打开的网页上登录 Google'), findsOneWidget);
      await tapOn(tester, key('service.openAgain'));
      final [first, second] = systemOf(tester).loginPages;
      expect(second, first);
      await _comeBack(tester);
      await tapOn(tester, key('service.logIn'));
      expect(find.byType(NewAccountPage), findsOneWidget);
    });

    testWidgets('a refusal starts it', (tester) async {
      await comeBack(tester, _phone(), link: _refusal);
      expect(find.textContaining('Google 没有让你登录'), findsOneWidget);
      await tapOn(tester, key('service.go'));
      expect(systemOf(tester).loginPages, hasLength(2));
      await _comeBack(tester);
      expect(find.text(address), findsOneWidget);
    });

    testWidgets('the server asks for an invite code when it needs one', (
      tester,
    ) async {
      final core = _phone();
      core.phone.servers[official]!.inviteCodes = {'U7K2'};
      await comeBack(tester, core, link: _answer);
      expect(key('login.inviteCode'), findsNothing);
      await tapOn(tester, key('service.logIn'));
      expect(find.textContaining('注册新账号要邀请码'), findsOneWidget);
      // The same answer will do.
      await typeInto(tester, key('login.inviteCode'), 'U7K2');
      await tapOn(tester, key('service.logIn'));
      expect(find.byType(NewAccountPage), findsOneWidget);
    });

    testWidgets('another way is as near as ever', (tester) async {
      await comeBack(tester, _phone());
      await tapOn(tester, key('service.otherWay'));
      expect(find.byType(ServicePage), findsNothing);
      expect(find.byType(WelcomePage), findsOneWidget);
      // What comes now is for a login that the user has left.
      await _comeBack(tester);
      await tapOn(tester, key('welcome.google'));
      expect(find.text(address), findsNothing);
      expect(key('service.go'), findsOneWidget);
    });

    testWidgets('an account logs in again there, too', (tester) async {
      final phone = MockPhone.regular(
        loginIdentity: const LoginIdentity.google(email: address),
      )..endSession(SessionReason.deviceGone);
      final core = MockUsirApp(
        phone: phone,
        links: {_answer: const LinkTarget.loginCallback(email: address)},
      );
      await startApp(tester, core);
      systemOf(tester).components.clear();
      await tapOn(tester, key('banner.readOnly'));
      await tapOn(tester, key('readOnly.logIn'));
      await withClock(
        Clock.fixed(pictureTime),
        () => tapOn(tester, key('service.go')),
      );
      await startAgain(tester, core, link: _answer);
      expect(key('login.inviteCode'), findsNothing);
      await tapOn(tester, key('service.logIn'));
      expect(phone.session.value.isLoggedIn, isTrue);
      expect(find.byType(HomeTabs), findsOneWidget);
    });
  });

  group('in a window that says when the user closes it', () {
    /// Starts the login, which stays open until the result is completed.
    Future<Completer<LoginPage>> openWindow(WidgetTester tester) async {
      final window = Completer<LoginPage>();
      await startApp(tester, _phone());
      systemOf(tester).loginWindow = window;
      await _openBrowser(tester);
      expect(canTap(tester, key('service.go')), isFalse);
      return window;
    }

    testWidgets('the answer comes before the window closes', (tester) async {
      final window = await openWindow(tester);
      await _comeBack(tester);
      expect(find.text(address), findsOneWidget);
      window.complete(LoginPage.opened);
      await settle(tester);
      expect(find.text(address), findsOneWidget);
      await tapOn(tester, key('service.logIn'));
      expect(find.byType(NewAccountPage), findsOneWidget);
    });

    testWidgets('so does a refusal', (tester) async {
      final window = await openWindow(tester);
      await _comeBack(tester, _refusal);
      window.complete(LoginPage.opened);
      await settle(tester);
      expect(find.textContaining('Google 没有让你登录'), findsOneWidget);
      expect(canTap(tester, key('service.go')), isTrue);
    });

    testWidgets('can be opened again after it was closed', (tester) async {
      final window = await openWindow(tester);
      window.complete(LoginPage.closed);
      await settle(tester);
      expect(canTap(tester, key('service.go')), isTrue);
      systemOf(tester).loginWindow = null;
      await tapOn(tester, key('service.go'));
      expect(systemOf(tester).loginPages, hasLength(2));
      expect(key('service.openAgain'), findsOneWidget);
    });
  });

  testWidgets('a new account needs an invite code, for the same answer', (
    tester,
  ) async {
    final core = newPhone(
      servers: [
        MockServer(inviteCodes: {'U7K2'}),
      ],
    );
    await startApp(tester, core);
    await _open(tester);
    await tapOn(tester, key('service.go'));
    expect(find.textContaining('注册新账号要邀请码'), findsOneWidget);
    await typeInto(tester, key('login.inviteCode'), 'wrong');
    await tapOn(tester, key('service.logIn'));
    expect(find.textContaining('这个邀请码用不了'), findsOneWidget);
    // The user does not have to go to the service again.
    systemOf(tester).serviceAccount = null;
    await typeInto(tester, key('login.inviteCode'), 'U7K2');
    await tapOn(tester, key('service.logIn'));
    expect(core.session.value.phase, SessionPhase.signedIn);
  });

  testWidgets('another account can be chosen when this one does not work', (
    tester,
  ) async {
    final core = _phone(
      signUpMethods: const [LoginMethod.email],
      accounts: {
        const LoginIdentity.google(email: 'old@example.org'): MockAccount(
          _userId,
        ),
      },
    );
    await startApp(tester, core);
    await _open(tester);
    await tapOn(tester, key('service.go'));
    expect(find.textContaining('这个 Google 账号在这台服务器上没有账号'), findsOneWidget);
    systemOf(tester).serviceAccount = 'old@example.org';
    await tapOn(tester, key('service.go'));
    expect(core.session.value.userId, _userId);
  });
}
