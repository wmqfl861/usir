// SPDX-License-Identifier: AGPL-3.0-only

// The mock of AuthApi logs in and signs up with a code or a login service as
// core/usir-ffi/src/api/auth.rs documents: one way in for old and new
// accounts, and what goes wrong on the way.

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

const _server = 'usir.test';
const _me = CodeAddress.email(address: ' Me@Example.org ');
const _known = LoginIdentity.email(address: 'me@example.org');

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

/// A phone without an account, and an account of [_known] on [_server].
MockUsirApp _core({MockAccount? account, List<Announcement>? announcements}) =>
    MockUsirApp(
      phone: MockPhone(
        servers: [
          MockServer(
            name: _server,
            announcements: announcements ?? const [],
            accounts: {_known: ?account},
          ),
        ],
      ),
    );

void main() {
  group('choosing a server', () {
    test('its name is what the user typed, in lower case', () async {
      final core = _core();
      final info = await core.auth().serverInfo(server: ' Usir.Test\n');
      expect(info.serverName, _server);
      expect(info.loginMethods, LoginMethod.values);
      expect(info.inviteCodeRequired, isFalse);
      core.phone.servers[_server]!.inviteCodes = {'welcome'};
      expect(
        (await core.auth().serverInfo(server: _server)).inviteCodeRequired,
        isTrue,
      );
    });

    test('what is no server, or not one that can be used, fails', () async {
      final core = _core();
      Future<void> ask(String server) => core.auth().serverInfo(server: server);
      for (final text in ['', 'https://usir.test', 'usir test', '服务器']) {
        await expectLater(
          ask(text),
          _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
          reason: text,
        );
      }
      await expectLater(
        ask('nowhere.example'),
        _throwsUsir('USIR_CLIENT_NETWORK', ErrorKind.network),
      );
      final server = core.phone.servers[_server]!;
      for (final (error, code, kind) in [
        (
          MockLoginErrors.serverUnsupported,
          'USIR_LOGIN_SERVER_UNSUPPORTED',
          ErrorKind.unsupported,
        ),
        (
          MockLoginErrors.serverMismatch,
          'USIR_LOGIN_SERVER_MISMATCH',
          ErrorKind.conflict,
        ),
      ]) {
        server.error = error;
        await expectLater(ask(_server), _throwsUsir(code, kind));
      }
    });

    test('its announcements are new only to an account on it', () async {
      const announcement = Announcement(
        id: 'a1',
        body: '服务器周六升级',
        updatedAtMs: 1,
        unread: true,
      );
      final core = _core(announcements: [announcement]);
      final before = await core.auth().serverInfo(server: _server);
      expect(before.announcements.single.unread, isFalse);
      core.phone.signIn('@umockaccountaaaa:$_server');
      final after = await core.auth().serverInfo(server: _server);
      expect(after.announcements.single, announcement);
    });
  });

  group('a code', () {
    test('gets a new account, or the one that is there', () async {
      final core = _core();
      final auth = core.auth();
      final sent = await auth.sendLoginCode(server: _server, to: _me);
      expect(sent.validMs, 600000);
      expect(sent.resendAfterMs, 60000);
      expect(core.authApi.codesSent, [_known]);
      expect(
        await auth.logInWithCode(code: MockCodeCheck.code),
        LoginOutcome.newAccount,
      );
      final session = core.session.value;
      expect(session.phase, SessionPhase.signedIn);
      expect(session.userId, endsWith(':$_server'));
      expect(await auth.loginIdentity(), _known);
      expect(core.phone.security.value.encryption, EncryptionState.ready);

      // Gone from this phone, still on the server.
      await auth.logOut(keepMessages: false);
      expect(core.session.value.phase, SessionPhase.signedOut);
      expect(await auth.loginIdentity(), isNull);
      await auth.sendLoginCode(server: _server, to: _me);
      expect(
        await auth.logInWithCode(code: MockCodeCheck.code),
        LoginOutcome.existingAccount,
      );
      expect(core.session.value.userId, session.userId);
      expect(core.phone.security.value.encryption, EncryptionState.notHeld);
    });

    test('goes only where one can go', () async {
      final auth = _core().auth();
      for (final to in const [
        CodeAddress.email(address: 'me'),
        CodeAddress.email(address: 'me@example'),
        CodeAddress.phone(number: '13800138000'),
        CodeAddress.phone(number: '+86 138'),
      ]) {
        await expectLater(
          auth.sendLoginCode(server: _server, to: to),
          _throwsUsir('USIR_LOGIN_ADDRESS_INVALID', ErrorKind.invalidInput),
        );
      }
      final core = _core();
      await core.auth().sendLoginCode(
        server: _server,
        to: const CodeAddress.phone(number: '+86 (138) 0013-8000'),
      );
      expect(core.authApi.codesSent, const [
        LoginIdentity.phone(number: '+8613800138000'),
      ]);
    });

    test('is wrong five times, then a new one has to come', () async {
      final auth = _core().auth();
      Future<void> logIn(String code) => auth.logInWithCode(code: code);
      await expectLater(
        logIn(MockCodeCheck.code),
        _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
      );
      await auth.sendLoginCode(server: _server, to: _me);
      for (var i = 0; i < 4; i++) {
        await expectLater(
          logIn('000000'),
          _throwsUsir('USIR_AUTH_CODE_INVALID', ErrorKind.invalidInput),
        );
      }
      for (final code in ['000000', MockCodeCheck.code]) {
        await expectLater(
          logIn(code),
          _throwsUsir('USIR_AUTH_CODE_EXPIRED', ErrorKind.invalidInput),
        );
      }
      await auth.sendLoginCode(server: _server, to: _me);
      await logIn(MockCodeCheck.code);
    });

    test('may not be sent', () async {
      final core = _core();
      core.authApi.codeError = MockLoginErrors.deliveryLimitExceeded;
      await expectLater(
        core.auth().sendLoginCode(server: _server, to: _me),
        throwsA(
          isA<UsirError>()
              .having((e) => e.kind, 'kind', ErrorKind.rateLimited)
              .having((e) => e.retryAfterMs, 'wait', BigInt.from(45000)),
        ),
      );
      expect(core.authApi.codesSent, isEmpty);
    });

    test('needs an invite code only for a new account', () async {
      final core = _core(account: MockAccount('@umockaccountaaaa:$_server'));
      core.phone.servers[_server]!.inviteCodes = {'welcome'};
      final auth = core.auth();
      const other = CodeAddress.phone(number: '+8613800138000');
      Future<void> send(CodeAddress to, [String? inviteCode]) =>
          auth.sendLoginCode(server: _server, to: to, inviteCode: inviteCode);
      Future<LoginOutcome> logIn() =>
          auth.logInWithCode(code: MockCodeCheck.code);

      await send(other);
      await expectLater(
        logIn(),
        _throwsUsir('USIR_AUTH_INVITE_CODE_REQUIRED', ErrorKind.forbidden),
      );
      // The code is used up.
      await expectLater(
        logIn(),
        _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
      );
      await expectLater(
        send(other, 'hello'),
        _throwsUsir('USIR_AUTH_INVITE_CODE_INVALID', ErrorKind.forbidden),
      );
      await send(_me);
      expect(await logIn(), LoginOutcome.existingAccount);
      await auth.logOut(keepMessages: false);
      await send(other, ' welcome ');
      expect(await logIn(), LoginOutcome.newAccount);
    });
  });

  group('ways to log in that the server does not take', () {
    test('fail, and for new accounts only if they cannot sign up', () async {
      final core = _core(account: MockAccount('@umockaccountaaaa:$_server'));
      core.phone.servers[_server]!.update(
        loginMethods: [LoginMethod.email],
        signUpMethods: [],
      );
      final auth = core.auth();
      final throwsDisabled = _throwsUsir(
        'USIR_AUTH_METHOD_DISABLED',
        ErrorKind.forbidden,
      );
      await expectLater(
        auth.sendLoginCode(
          server: _server,
          to: const CodeAddress.phone(number: '+8613800138000'),
        ),
        throwsDisabled,
      );
      await expectLater(
        auth.startServiceLogin(server: _server, service: LoginService.google),
        throwsDisabled,
      );
      await expectLater(
        auth.prepareHumanCheck(server: _server, method: LoginMethod.apple),
        throwsDisabled,
      );
      await auth.sendLoginCode(
        server: _server,
        to: const CodeAddress.email(address: 'new@example.org'),
      );
      await expectLater(
        auth.logInWithCode(code: MockCodeCheck.code),
        throwsDisabled,
      );
      await auth.sendLoginCode(server: _server, to: _me);
      await auth.logInWithCode(code: MockCodeCheck.code);
    });
  });

  test('the login passphrase is asked for with the same code', () async {
    final account = MockAccount(
      '@umockaccountaaaa:$_server',
      loginGuard: 'correct horse',
    );
    final auth = _core(account: account).auth();
    await auth.sendLoginCode(server: _server, to: _me);
    Future<LoginOutcome> logIn([String? guard]) =>
        auth.logInWithCode(code: MockCodeCheck.code, loginGuard: guard);
    await expectLater(
      logIn(),
      _throwsUsir('USIR_AUTH_LOGIN_GUARD_REQUIRED', ErrorKind.unauthorized),
    );
    for (var i = 0; i < 4; i++) {
      await expectLater(
        logIn('wrong horse'),
        throwsA(
          isA<UsirError>()
              .having((e) => e.code, 'code', 'USIR_AUTH_LOGIN_GUARD_INVALID')
              .having((e) => e.retryAfterMs, 'wait', BigInt.zero),
        ),
      );
    }
    await expectLater(
      logIn('wrong horse'),
      throwsA(
        isA<UsirError>().having(
          (e) => e.retryAfterMs,
          'wait',
          BigInt.from(60000),
        ),
      ),
    );
    expect(account.wrongGuards, 5);
    expect(account.lastWrongGuardAtMs, isNotNull);
    expect(await logIn(' correct horse '), LoginOutcome.existingAccount);
    expect(account.wrongGuards, 0);
  });

  group('a login service', () {
    const google = LoginIdentity.google(email: 'me@example.org');

    test('answers with an identity token of its component', () async {
      final core = _core();
      final auth = core.auth();
      final prompt = await auth.startServiceLogin(
        server: _server,
        service: LoginService.google,
      );
      expect(prompt.nonce, isNotEmpty);
      expect(prompt.url, startsWith('https://'));
      expect(
        await auth.logInWithService(idToken: 'me@example.org'),
        LoginOutcome.newAccount,
      );
      expect(await auth.loginIdentity(), google);
    });

    test('or with a link, which says whose answer it is', () async {
      final core = _core();
      core.links['usir://oidc#state'] = const LinkTarget.loginCallback(
        email: 'me@example.org',
      );
      Future<LinkTarget> open() => core.openLink(
        link: 'usir://oidc#state',
        entry: const LinkEntry.opened(),
      );

      // Nobody asked for one.
      expect(
        await open(),
        const LinkTarget.notHere(kind: LinkKind.loginCallback),
      );
      final auth = core.auth();
      await auth.startServiceLogin(
        server: _server,
        service: LoginService.google,
      );
      await expectLater(
        auth.logInWithService(),
        _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
      );
      expect(
        await open(),
        const LinkTarget.loginCallback(email: 'me@example.org'),
      );
      expect(await auth.logInWithService(), LoginOutcome.newAccount);
      expect(await auth.loginIdentity(), google);

      core.linkErrors['usir://oidc#error'] = MockLoginErrors.serviceFailed;
      await expectLater(
        core.openLink(
          link: 'usir://oidc#error',
          entry: const LinkEntry.opened(),
        ),
        _throwsUsir('USIR_LOGIN_SERVICE_FAILED', ErrorKind.unavailable),
      );
    });

    test('goes on with an invite code, and may have no page', () async {
      final core = _core();
      core.phone.servers[_server]!.inviteCodes = {'welcome'};
      core.authApi.servicesWithoutPage.add(LoginService.apple);
      final auth = core.auth();
      final prompt = await auth.startServiceLogin(
        server: _server,
        service: LoginService.apple,
      );
      expect(prompt.url, isNull);
      await expectLater(
        auth.logInWithService(idToken: 'me@example.org'),
        _throwsUsir('USIR_AUTH_INVITE_CODE_REQUIRED', ErrorKind.forbidden),
      );
      expect(
        await auth.logInWithService(
          idToken: 'me@example.org',
          inviteCode: 'welcome',
        ),
        LoginOutcome.newAccount,
      );
    });
  });

  group('a login that the app was closed in the middle of', () {
    test('goes on for as long as the code counts', () async {
      var now = DateTime.utc(2027);
      await withClock(Clock(() => now), () async {
        final auth = _core().auth();
        expect(await auth.loginUnderWay(), isNull);
        await auth.sendLoginCode(
          server: _server,
          to: _me,
          inviteCode: 'friends',
        );
        for (final (seconds, validMs, resendAfterMs) in [
          (0, 600000, 60000),
          (90, 510000, 0),
        ]) {
          now = now.add(Duration(seconds: seconds));
          expect(
            await auth.loginUnderWay(),
            LoginUnderWay.code(
              server: _server,
              to: const CodeAddress.email(address: 'me@example.org'),
              inviteCode: 'friends',
              sent: CodeSent(validMs: validMs, resendAfterMs: resendAfterMs),
            ),
          );
        }
        now = now.add(const Duration(milliseconds: 510000));
        expect(await auth.loginUnderWay(), isNull);
      });
    });

    test('is over once the user is in, or has logged out', () async {
      final auth = _core().auth();
      await auth.sendLoginCode(server: _server, to: _me);
      await auth.logInWithCode(code: MockCodeCheck.code);
      expect(await auth.loginUnderWay(), isNull);
      await auth.logOut(keepMessages: true);
      await auth.sendLoginCode(server: _server, to: _me);
      expect(await auth.loginUnderWay(), isNotNull);
      await auth.logOut(keepMessages: false);
      expect(await auth.loginUnderWay(), isNull);
    });

    test('goes on at the same page of a login service', () async {
      final auth = _core().auth();
      final prompt = await auth.startServiceLogin(
        server: _server,
        service: LoginService.apple,
      );
      expect(
        await auth.loginUnderWay(),
        LoginUnderWay.service(
          server: _server,
          service: LoginService.apple,
          url: prompt.url!,
        ),
      );
    });
  });

  group('the puzzle against mass registration', () {
    test('is solved ahead of time, once for each login', () async {
      final core = _core();
      core.authApi.holdHumanChecks = true;
      final auth = core.auth();
      Future<TaskHandle> prepare() =>
          auth.prepareHumanCheck(server: _server, method: LoginMethod.email);
      final task = await prepare();
      expect(await prepare(), same(task));

      // Sending the code waits for it.
      var sent = false;
      final sending = auth
          .sendLoginCode(server: _server, to: _me)
          .then((_) => sent = true);
      await pumpEventQueue();
      expect(sent, isFalse);
      core.authApi.humanChecks.single.finish();
      await sending;
      expect(await prepare(), isNot(same(task)));
    });

    test('is solved then when the app did not ask for it', () async {
      final core = _core();
      await core.auth().sendLoginCode(server: _server, to: _me);
      expect(core.authApi.humanChecks.single.ended, isTrue);

      // Or when it was cancelled.
      final task = await core.auth().prepareHumanCheck(
        server: _server,
        method: LoginMethod.email,
      );
      await task.cancel();
      await core.auth().sendLoginCode(server: _server, to: _me);
    });
  });

  group('when the account is on another phone', () {
    const account = '@umockaccountaaaa:$_server';

    Future<MockUsirApp> takeOver() async {
      final core = _core(account: MockAccount(account));
      core.phone.inUseElsewhere.add(account);
      await core.auth().sendLoginCode(server: _server, to: _me);
      await core.auth().logInWithCode(code: MockCodeCheck.code);
      expect(core.session.value.phase, SessionPhase.takeoverPending);
      return core;
    }

    test('the login is a takeover until it is completed', () async {
      final core = await takeOver();
      await core.auth().completeTakeover();
      expect(core.session.value.phase, SessionPhase.signedIn);
      expect(core.session.value.userId, account);
      await expectLater(
        core.auth().completeTakeover(),
        _throwsUsir('USIR_AUTH_TAKEOVER_NOT_FOUND', ErrorKind.notFound),
      );
    });

    test('or over before that, here or on the old phone', () async {
      for (final end in <Future<void> Function(MockUsirApp core)>[
        (core) async => core.phone.endSession(SessionReason.takeoverEnded),
        (core) => core.auth().logOut(keepMessages: true),
        (core) => core.auth().logOut(keepMessages: false),
      ]) {
        final core = await takeOver();
        await end(core);
        // This phone had no messages of the account, and has none again.
        expect(
          core.session.value,
          const SessionState(
            phase: SessionPhase.signedOut,
            reason: SessionReason.takeoverEnded,
          ),
        );
        expect(await core.auth().loginIdentity(), isNull);
      }
    });

    test('messages that were here before outlive it', () async {
      final phone = MockPhone.regular();
      final core = MockUsirApp(phone: phone);
      final userId = phone.session.value.userId!;
      Future<void> logInAgain() async {
        await core.auth().sendLoginCode(server: _server, to: _me);
        await core.auth().logInWithCode(code: MockCodeCheck.code);
        expect(core.session.value.phase, SessionPhase.takeoverPending);
      }

      phone
        ..inUseElsewhere.add(userId)
        ..endSession(SessionReason.deviceGone);
      final readOnly = SessionState(
        phase: SessionPhase.readOnly,
        userId: userId,
        reason: SessionReason.takeoverEnded,
      );
      await logInAgain();
      phone.endSession(SessionReason.takeoverEnded);
      expect(core.session.value, readOnly);
      await logInAgain();
      await core.auth().logOut(keepMessages: true);
      expect(core.session.value, readOnly);
      expect(await core.auth().loginIdentity(), MockPhone.defaultIdentity);

      // Unless the user wants them gone.
      await logInAgain();
      await core.auth().logOut(keepMessages: false);
      expect(core.session.value.phase, SessionPhase.signedOut);
      expect(await core.auth().loginIdentity(), isNull);
    });
  });

  group('an account that has to log in again', () {
    test('goes on with its messages', () async {
      final phone = MockPhone.regular();
      final core = MockUsirApp(phone: phone);
      final userId = phone.session.value.userId;
      phone.endSession(SessionReason.deviceGone);
      expect(
        core.session.value,
        SessionState(
          phase: SessionPhase.readOnly,
          userId: userId,
          reason: SessionReason.deviceGone,
        ),
      );
      expect(await core.auth().loginIdentity(), MockPhone.defaultIdentity);
      await core.auth().sendLoginCode(server: _server, to: _me);
      expect(
        await core.auth().logInWithCode(code: MockCodeCheck.code),
        LoginOutcome.existingAccount,
      );
      expect(
        core.session.value,
        SessionState(phase: SessionPhase.signedIn, userId: userId),
      );
      // The keys went with the login that is over.
      expect(phone.security.value.encryption, EncryptionState.notHeld);
    });

    test('keeps its keys while it has been nowhere else', () async {
      for (final isElsewhere in [false, true]) {
        final phone = MockPhone.regular()
          ..updateSecurity(recovery: RecoveryState.key);
        final auth = MockUsirApp(phone: phone).auth();
        if (isElsewhere) phone.inUseElsewhere.add(phone.session.value.userId!);
        phone.endSession(SessionReason.logInAgain);
        await auth.sendLoginCode(server: _server, to: _me);
        await auth.logInWithCode(code: MockCodeCheck.code);
        final SecurityState(:encryption, :recovery) = phone.security.value;
        expect(
          (encryption, recovery),
          isElsewhere
              ? (EncryptionState.notHeld, RecoveryState.missing)
              : (EncryptionState.ready, RecoveryState.key),
        );
      }
    });

    test('or on another phone brings what is set up for recovery', () async {
      final phone = MockPhone.regular();
      final core = MockUsirApp(phone: phone);
      final address = switch (MockPhone.defaultIdentity) {
        LoginIdentity_Email(:final address) => address,
        _ => throw StateError('the mock logs in with an email address'),
      };
      Future<void> newPhone() async {
        await core.auth().logOut(keepMessages: false);
        await core.auth().sendLoginCode(
          server: _server,
          to: CodeAddress.email(address: address),
        );
        await core.auth().logInWithCode(code: MockCodeCheck.code);
        expect(phone.security.value.encryption, EncryptionState.notHeld);
      }

      await core.security().setRecovery(secret: 'correct horse battery');
      await newPhone();
      expect(phone.security.value.recovery, RecoveryState.password);
      final restored = await core.backup().restoreFromServer(
        secret: 'correct horse battery',
      );
      await restored.wait();
      expect(phone.security.value.encryption, EncryptionState.ready);

      final key = core.security().generateRecoveryKey();
      await core.security().resetIdentity(secret: key);
      await core.securityApi.reauths.single.verified();
      await newPhone();
      expect(phone.security.value.recovery, RecoveryState.key);
      await (await core.backup().restoreFromServer(secret: key)).wait();
      expect(phone.security.value.encryption, EncryptionState.ready);
    });

    test('lets no other account in, new or not', () async {
      final phone = MockPhone.regular();
      final core = MockUsirApp(phone: phone);
      final server = phone.servers[_server]!;
      server.accounts[const LoginIdentity.phone(number: '+8613800138000')] =
          MockAccount('@uanotheraccountaa:$_server');
      phone.endSession(SessionReason.logInAgain);
      for (final to in const [
        CodeAddress.phone(number: '+8613800138000'),
        CodeAddress.email(address: 'new@example.org'),
      ]) {
        await core.auth().sendLoginCode(server: _server, to: to);
        await expectLater(
          core.auth().logInWithCode(code: MockCodeCheck.code),
          _throwsUsir('USIR_LOGIN_OTHER_ACCOUNT', ErrorKind.conflict),
        );
      }
      expect(core.session.value.phase, SessionPhase.readOnly);
      expect(server.accounts, hasLength(2));
    });

    test('with a key identity needs no backup, if only that', () async {
      final phone = MockPhone.keyIdentity();
      final auth = MockUsirApp(phone: phone).auth();
      phone.endSession(SessionReason.logInAgain);
      await auth.logInAgainWithKey();
      expect(phone.session.value.phase, SessionPhase.signedIn);

      phone.endSession(SessionReason.deviceGone);
      final throwsNoKey = _throwsUsir(
        'USIR_SECURITY_NO_KEY_IDENTITY',
        ErrorKind.notFound,
      );
      await expectLater(auth.logInAgainWithKey(), throwsNoKey);
      await auth.logInWithMnemonic(
        server: _server,
        mnemonic: MockMnemonics.text(0),
      );
      await auth.logOut(keepMessages: true);
      expect(phone.session.value.reason, SessionReason.loggedOut);
      expect(await auth.loginIdentity(), const LoginIdentity.key());
      await expectLater(auth.logInAgainWithKey(), throwsNoKey);
    });

    test('with a key identity goes on replacing its key', () async {
      final phone = MockPhone.keyIdentity();
      final auth = MockUsirApp(phone: phone).auth();
      phone
        ..updateSecurity(
          keyReplacement: KeyReplacement.underWay,
          alerts: [SecurityAlert.keyLeaked, SecurityAlert.identityReplaced],
        )
        ..endSession(SessionReason.logInAgain);
      await auth.logInAgainWithKey();
      final SecurityState(:encryption, :keyReplacement, :alerts) =
          phone.security.value;
      expect(keyReplacement, KeyReplacement.underWay);
      expect(encryption, EncryptionState.settingUp);
      // It gets its identity from the server again.
      expect(alerts, [SecurityAlert.keyLeaked]);

      // Another phone knows nothing of that.
      await auth.logOut(keepMessages: false);
      await auth.logInWithMnemonic(
        server: _server,
        mnemonic: MockMnemonics.text(0),
      );
      expect(phone.security.value.keyReplacement, KeyReplacement.none);
      expect(phone.security.value.alerts, isEmpty);
    });

    test('with a key identity whose archive is lost', () async {
      final phone = MockPhone.keyIdentity();
      final userId = phone.session.value.userId;
      final auth = MockUsirApp(phone: phone).auth();
      for (final reason in [
        SessionReason.archiveDamaged,
        SessionReason.archiveKeyMissing,
      ]) {
        phone.endSession(reason);
        expect(await auth.loginIdentity(), const LoginIdentity.key());
        phone.serverError = MockErrors.offline;
        await expectLater(
          auth.logInAgainWithKey(),
          _throwsUsir('USIR_CLIENT_NETWORK', ErrorKind.network),
        );
        expect(phone.session.value.reason, reason);
        phone.serverError = null;
        await auth.logInAgainWithKey();
        expect(
          phone.session.value,
          SessionState(phase: SessionPhase.signedIn, userId: userId),
        );
        expect(phone.key, isNotNull);
      }

      // Not one that a newer version of the app wrote: updating brings it
      // back.
      final throwsNoKey = _throwsUsir(
        'USIR_SECURITY_NO_KEY_IDENTITY',
        ErrorKind.notFound,
      );
      phone.endSession(SessionReason.archiveTooNew);
      expect(await auth.loginIdentity(), const LoginIdentity.key());
      await expectLater(auth.logInAgainWithKey(), throwsNoKey);

      // Starting over takes the key along.
      phone.endSession(SessionReason.archiveDamaged);
      await auth.logOut(keepMessages: false);
      expect(await auth.loginIdentity(), isNull);
      await expectLater(auth.logInAgainWithKey(), throwsNoKey);

      final regular = MockPhone.regular()
        ..endSession(SessionReason.archiveDamaged);
      final regularAuth = MockUsirApp(phone: regular).auth();
      expect(await regularAuth.loginIdentity(), isNull);
      await expectLater(regularAuth.logInAgainWithKey(), throwsNoKey);
    });

    test('with a key identity whose key is damaged as well', () async {
      final phone = MockPhone.keyIdentity();
      final core = MockUsirApp(phone: phone);
      final auth = core.auth();
      phone.endSession(SessionReason.logInAgain);
      final inUse = _throwsUsir(
        'USIR_SECURITY_KEY_IDENTITY_IN_USE',
        ErrorKind.conflict,
      );
      await expectLater(auth.discardKeyIdentity(), inUse);

      core.authApi.storedKeyError = MockSecurityErrors.keyIdentityUnreadable;
      await expectLater(
        auth.logInAgainWithKey(),
        _throwsUsir(
          'USIR_SECURITY_KEY_IDENTITY_UNREADABLE',
          ErrorKind.internal,
        ),
      );
      await auth.discardKeyIdentity();
      await auth.logInWithMnemonic(
        server: _server,
        mnemonic: MockMnemonics.text(0),
      );
      expect(phone.session.value.phase, SessionPhase.signedIn);

      // Not while the account is in use.
      core.authApi.storedKeyError = MockSecurityErrors.keyIdentityUnreadable;
      await expectLater(auth.discardKeyIdentity(), inUse);
    });
  });

  test('a server that does not answer', () async {
    final core = _core();
    core.phone.serverError = MockErrors.offline;
    final auth = core.auth();
    final throwsOffline = _throwsUsir('USIR_CLIENT_NETWORK', ErrorKind.network);
    await expectLater(auth.serverInfo(server: _server), throwsOffline);
    await expectLater(
      auth.sendLoginCode(server: _server, to: _me),
      throwsOffline,
    );
    await expectLater(
      auth.startServiceLogin(server: _server, service: LoginService.apple),
      throwsOffline,
    );
  });
}
