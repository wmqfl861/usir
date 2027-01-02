// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/session.dart';
import 'package:usir_app/features/account/archive_unavailable_page.dart';
import 'package:usir_app/features/account/code_page.dart';
import 'package:usir_app/features/account/new_account_page.dart';
import 'package:usir_app/features/account/read_only_page.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/me/privacy_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/features/recovery/recovery_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../features/account/pages.dart';
import '../support/page_goldens.dart';
import '../support/taps.dart';

const _userId = '@umockaccountaaaa:$official';

/// The phone of a key identity whose history cannot be opened.
MockUsirApp _keyIdentity(SessionReason reason) =>
    MockUsirApp(phone: MockPhone.keyIdentity()..endSession(reason));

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

/// Says only when the test does what login was under way.
class _SlowMemory extends MockAuthApi {
  final answer = Completer<LoginUnderWay?>();

  @override
  Future<LoginUnderWay?> loginUnderWay() => answer.future;
}

void main() {
  setUpGoldens();

  pageGolden(
    'new_account',
    opened: false,
    page: () => NewAccountPage(onNext: () {}),
  );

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

  pageGolden(
    'archive_damaged',
    opened: false,
    core: () => MockUsirApp(
      phone: MockPhone.regular()..endSession(SessionReason.archiveDamaged),
    ),
    page: () =>
        const ArchiveUnavailablePage(reason: SessionReason.archiveDamaged),
  );

  pageGolden(
    'archive_with_key',
    opened: false,
    core: () => _keyIdentity(SessionReason.archiveDamaged),
    page: () =>
        const ArchiveUnavailablePage(reason: SessionReason.archiveDamaged),
  );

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
    await tapOn(tester, key('newAccount.next'));
    expect(find.byType(RecoveryPage), findsOneWidget);
  });

  group('when the app is closed while the user looks for the code,', () {
    Future<void> atStart(Future<void> Function() act) =>
        withClock(Clock.fixed(pictureTime), act);

    /// From the first page to the one for the code, on [core]. Then the app
    /// starts once more, after [away].
    Future<void> comeBack(
      WidgetTester tester,
      MockUsirApp core, {
      Duration away = const Duration(minutes: 3),
    }) async {
      await startApp(tester, core);
      await atStart(() => askForCode(tester));
      expect(find.byType(CodePage), findsOneWidget);
      await startApp(tester, core, at: pictureTime.add(away));
    }

    testWidgets('it starts with the page for it', (tester) async {
      final core = newPhone();
      await comeBack(tester, core);
      expect(find.textContaining('$address，7 分钟内有效'), findsOneWidget);
      expect(canTap(tester, key('code.resend')), isTrue);
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      expect(core.authApi.codesSent, hasLength(1));
      // What comes after a login that was not closed in between.
      expect(find.byType(NewAccountPage), findsOneWidget);
    });

    testWidgets('the first page is below that, with the same server', (
      tester,
    ) async {
      final core = newPhone(servers: [MockServer(name: own)]);
      await atStart(
        () => core.auth().sendLoginCode(
          server: own,
          to: const CodeAddress.email(address: address),
        ),
      );
      await startApp(tester, core);
      expect(find.byType(CodePage), findsOneWidget);
      await goBack(tester);
      expect(find.byType(CodePage), findsNothing);
      expect(find.byType(WelcomePage), findsOneWidget);
      expect(find.text(own), findsOneWidget);
      expect(canTap(tester, key('welcome.email')), isTrue);
    });

    testWidgets('another code takes the same invite code', (tester) async {
      final server = MockServer(inviteCodes: {'friends'});
      final core = newPhone(servers: [server]);
      await startApp(tester, core);
      await tapOn(tester, key('welcome.email'));
      await typeInto(tester, key('address.field'), address);
      await typeInto(tester, key('login.inviteCode'), 'friends');
      await atStart(() => tapOn(tester, key('address.send')));
      await startApp(
        tester,
        core,
        at: pictureTime.add(const Duration(minutes: 1)),
      );
      await tapOn(tester, key('code.resend'));
      expect(core.authApi.codesSent, hasLength(2));
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      expect(find.byType(NewAccountPage), findsOneWidget);
    });

    testWidgets('a code that has expired does not count', (tester) async {
      await comeBack(tester, newPhone(), away: const Duration(minutes: 10));
      expect(find.byType(CodePage), findsNothing);
      expect(find.byType(WelcomePage), findsOneWidget);
    });

    testWidgets('an account logs in again there, too', (tester) async {
      final phone = MockPhone.regular()..endSession(SessionReason.deviceGone);
      final core = MockUsirApp(phone: phone);
      await startApp(tester, core);
      await tapOn(tester, key('banner.readOnly'));
      await atStart(() => tapOn(tester, key('readOnly.logIn')));
      expect(find.byType(CodePage), findsOneWidget);
      await startApp(tester, core);
      await typeInto(tester, key('code.field'), MockCodeCheck.code);
      expect(find.byType(CodePage), findsNothing);
      expect(phone.session.value.isLoggedIn, isTrue);
      expect(find.byType(HomeTabs), findsOneWidget);
    });

    testWidgets('the first page does not show up before', (tester) async {
      final auth = _SlowMemory();
      final core = MockUsirApp(
        phone: MockPhone(servers: [MockServer()]),
        auth: auth,
      );
      await startApp(tester, core);
      expect(find.byType(PageLoading), findsOneWidget);
      expect(find.byType(WelcomePage), findsNothing);
      auth.answer.complete(
        const LoginUnderWay.code(
          server: official,
          to: CodeAddress.phone(number: '+8613800138000'),
          sent: CodeSent(validMs: 20000, resendAfterMs: 0),
        ),
      );
      // It is there at once, instead of moving in over the first page.
      await tester.pump();
      await tester.pump();
      expect(find.byType(WelcomePage), findsNothing);
      expect(find.byType(CodePage).hitTestable(), findsOneWidget);
      expect(find.textContaining('，1 分钟内有效'), findsOneWidget);
      await settle(tester);
    });

    testWidgets('and nothing remembers it, it starts as ever', (tester) async {
      final auth = _SlowMemory();
      final core = MockUsirApp(
        phone: MockPhone(servers: [MockServer()]),
        auth: auth,
      );
      await startApp(tester, core);
      auth.answer.complete(null);
      await settle(tester);
      expect(find.byType(WelcomePage), findsOneWidget);
    });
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

  testWidgets('the way back in is on the same server', (tester) async {
    final phone = MockPhone.regular();
    final server = serverOfAccount(phone.session.value.userId!);
    expect(server, isNot(official));
    await startApp(tester, MockUsirApp(phone: phone));
    phone.removeAccount();
    await settle(tester);
    expect(
      find.descendant(of: key('welcome.server'), matching: find.text(server)),
      findsOneWidget,
    );
    expect(key('welcome.email'), findsOneWidget);
  });

  testWidgets('an account that cannot be used keeps the tabs', (tester) async {
    final phone = MockPhone.regular();
    await startApp(tester, MockUsirApp(phone: phone));
    phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('a suspension closes no pages, and no more does its end', (
    tester,
  ) async {
    final phone = MockPhone.regular();
    await startApp(tester, MockUsirApp(phone: phone));
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.privacy'));
    for (final suspension in [MockPhone.suspension(), null]) {
      phone.suspend(suspension);
      await settle(tester);
      expect(find.byType(PrivacyPage), findsOneWidget, reason: '$suspension');
    }
  });

  testWidgets('pages close when an account is logged in again, suspended or '
      'not', (tester) async {
    final phone = MockPhone.regular();
    final userId = phone.session.value.userId!;
    await startApp(tester, MockUsirApp(phone: phone));
    await tapOn(tester, key('tab.me'));
    for (final logIn in [
      () => phone.signIn(userId),
      () => phone.suspend(MockPhone.suspension()),
    ]) {
      phone.endSession(SessionReason.loggedOut);
      await settle(tester);
      await tapOn(tester, key('banner.readOnly'));
      expect(find.byType(ReadOnlyPage), findsOneWidget);
      logIn();
      await settle(tester);
      expect(find.byType(ReadOnlyPage), findsNothing);
      expect(find.byType(HomeTabs), findsOneWidget);
    }
  });

  /// Logs in to an account from before.
  Future<MockUsirApp> logIn(
    WidgetTester tester, {
    bool inUseElsewhere = false,
  }) async {
    final core = newPhone(
      servers: [
        MockServer(
          accounts: {
            const LoginIdentity.email(address: address): MockAccount(_userId),
          },
        ),
      ],
    );
    if (inUseElsewhere) core.phone.inUseElsewhere.add(_userId);
    await startApp(tester, core);
    await askForCode(tester);
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    expect(find.byType(BringOverPage), findsOneWidget);
    return core;
  }

  testWidgets('the messages come first after logging in', (tester) async {
    await logIn(tester);
    expect(find.textContaining('以前的聊天记录还不在这台手机上'), findsOneWidget);
    await tapOn(tester, key('moving.start'));
    await tapOn(tester, key('dialog.confirm'));
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('the messages do not wait once the account can only be read', (
    tester,
  ) async {
    final core = await logIn(tester);
    core.phone.endSession(SessionReason.deviceGone);
    await settle(tester);
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('the messages come first for a suspended account, too', (
    tester,
  ) async {
    final core = await logIn(tester);
    core.phone.suspend(MockPhone.suspension());
    await settle(tester);
    expect(find.textContaining('以前的聊天记录还不在这台手机上'), findsOneWidget);
    core.phone.suspend(null);
    await settle(tester);
    expect(find.byType(BringOverPage), findsOneWidget);
    core.phone.suspend(MockPhone.suspension());
    await settle(tester);
    await tapOn(tester, key('moving.start'));
    await tapOn(tester, key('dialog.confirm'));
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  group('an account on another phone', () {
    testWidgets('comes over without its messages', (tester) async {
      final core = await logIn(tester, inUseElsewhere: true);
      await tapOn(tester, key('moving.start'));
      await tapOn(tester, find.text('取消'));
      expect(core.session.value.phase, SessionPhase.takeoverPending);

      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('moving.start'));
      await tapOn(tester, key('dialog.confirm'));
      expect(find.textContaining('连不上服务器'), findsOneWidget);

      core.phone.serverError = null;
      await tapOn(tester, key('moving.start'));
      await tapOn(tester, key('dialog.confirm'));
      expect(core.session.value.phase, SessionPhase.signedIn);
      // The user has had the choice, and is not asked again.
      expect(find.byType(HomeTabs), findsOneWidget);
    });

    testWidgets('stays there when the user gives up', (tester) async {
      final core = await logIn(tester, inUseElsewhere: true);
      await tapOn(tester, key('moving.giveUp'));
      expect(core.session.value.phase, SessionPhase.signedOut);
      expect(find.textContaining('账号还在原来的手机上'), findsOneWidget);
    });

    testWidgets('stays there when the login ends otherwise', (tester) async {
      final core = await logIn(tester, inUseElsewhere: true);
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
      final canRepair = reason == SessionReason.archiveDamaged;
      expect(key('archive.repair'), canRepair ? findsOneWidget : findsNothing);
      return core;
    }

    testWidgets('goes only when the user says so', (tester) async {
      final core = await start(tester, SessionReason.archiveDamaged);
      expect(key('archive.logIn'), findsNothing);
      await tapOn(tester, key('archive.startOver'));
      expect(find.textContaining('12 个词或者密钥文件'), findsOneWidget);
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

    testWidgets('leaves the key of a key identity', (tester) async {
      final core = _keyIdentity(SessionReason.archiveKeyMissing);
      await startApp(tester, core);
      core.phone.serverError = MockErrors.offline;
      await tapOn(tester, key('archive.logIn'));
      expect(find.textContaining('连不上服务器'), findsOneWidget);

      // Starting over would take the key along, which the user learns first.
      await tapOn(tester, key('archive.startOver'));
      expect(find.textContaining('密钥也会一起删掉'), findsOneWidget);
      await tapOn(tester, find.text('取消'));

      core.phone.serverError = null;
      await tapOn(tester, key('archive.logIn'));
      expect(core.session.value.phase, SessionPhase.signedIn);
      expect(find.byType(HomeTabs), findsOneWidget);
    });

    testWidgets('and the key damaged as well', (tester) async {
      final core = _keyIdentity(SessionReason.archiveDamaged);
      core.authApi.storedKeyError = MockSecurityErrors.keyIdentityUnreadable;
      await startApp(tester, core);
      await tapOn(tester, key('archive.logIn'));
      expect(find.textContaining('手机上的密钥坏了'), findsOneWidget);
      await tapOn(tester, key('archive.startOver'));
      await tapOn(tester, key('dialog.confirm'));
      expect(find.byType(WelcomePage), findsOneWidget);
    });

    testWidgets('of a newer app keeps the key, too', (tester) async {
      await startApp(tester, _keyIdentity(SessionReason.archiveTooNew));
      expect(find.byType(ArchiveUnavailablePage), findsOneWidget);
      expect(key('archive.logIn'), findsNothing);
      expect(key('archive.startOver'), findsNothing);
    });
  });
}
