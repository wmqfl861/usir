// SPDX-License-Identifier: AGPL-3.0-only

// The mock of AuthApi for the account on this phone, as
// core/usir-ffi/src/api/auth.rs documents: logging out, deleting the
// account, the login passphrase, the second verification before them, and
// what becomes of a damaged archive.

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

const _google = LoginIdentity.google(email: 'me@example.org');

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

final _throwsNoSession = _throwsUsir(
  'USIR_CLIENT_NO_SESSION',
  ErrorKind.unauthorized,
);

void main() {
  test('logging out keeps the messages, or nothing', () async {
    final core = MockUsirApp(
      phone: MockPhone.regular(recoverySecret: 'correct horse battery'),
    );
    final userId = core.session.value.userId;
    await core.auth().logOut(keepMessages: true);
    expect(
      core.session.value,
      SessionState(
        phase: SessionPhase.readOnly,
        userId: userId,
        reason: SessionReason.loggedOut,
      ),
    );
    await expectLater(core.auth().loginGuard(), _throwsNoSession);

    await core.auth().logOut(keepMessages: false);
    expect(
      core.session.value,
      const SessionState(phase: SessionPhase.signedOut),
    );
    expect(core.phone.recoverySecret, isNull);
    expect(core.phone.security.value.encryption, EncryptionState.unknown);
    // Again, and without an account, as after an archive that nobody can
    // open.
    await core.auth().logOut(keepMessages: true);
    core.phone.endSession(SessionReason.archiveKeyMissing);
    expect(core.session.value.phase, SessionPhase.archiveUnavailable);
    await core.auth().logOut(keepMessages: false);
    expect(core.session.value.phase, SessionPhase.signedOut);
  });

  group('deleting the account', () {
    test('needs the second verification', () async {
      final core = MockUsirApp(phone: MockPhone.regular());
      final reauth = (await core.auth().deleteAccount(keepMessages: true))!;
      expect(reauth.identity(), MockPhone.defaultIdentity);
      final throwsInvalid = _throwsUsir(
        'USIR_CLIENT_INVALID_INPUT',
        ErrorKind.invalidInput,
      );
      await expectLater(
        reauth.verifyCode(code: MockCodeCheck.code),
        throwsInvalid,
      );
      await expectLater(reauth.startService(), throwsInvalid);
      expect(await reauth.sendCode(), MockCodeCheck.sent);
      await expectLater(
        reauth.verifyCode(code: '000000'),
        _throwsUsir('USIR_AUTH_CODE_INVALID', ErrorKind.invalidInput),
      );
      expect(core.session.value.phase, SessionPhase.signedIn);
      await reauth.verifyCode(code: MockCodeCheck.code);
      expect(core.session.value.phase, SessionPhase.readOnly);
      expect(core.session.value.reason, SessionReason.accountDeleted);
    });

    test('asks for the login passphrase, too', () async {
      final core = MockUsirApp(phone: MockPhone.regular());
      await core.auth().setLoginGuard(passphrase: 'correct horse');
      final reauth = (await core.auth().deleteAccount(keepMessages: false))!;
      await reauth.sendCode();
      await expectLater(
        reauth.verifyCode(code: MockCodeCheck.code),
        _throwsUsir('USIR_AUTH_LOGIN_GUARD_REQUIRED', ErrorKind.unauthorized),
      );
      await reauth.verifyCode(
        code: MockCodeCheck.code,
        loginGuard: 'correct horse',
      );
      expect(core.session.value.phase, SessionPhase.signedOut);
    });

    test('waits until the account owns no community', () async {
      final core = MockUsirApp(phone: MockPhone.regular());
      final id = await core.communities().createCommunity(
        community: const NewCommunity(name: '读书会', joinMode: JoinMode.open),
      );
      final reauth = (await core.auth().deleteAccount(keepMessages: false))!;
      await reauth.sendCode();
      final throwsOwner = _throwsUsir(
        'USIR_AUTH_OWNS_COMMUNITIES',
        ErrorKind.conflict,
      );
      await expectLater(
        reauth.verifyCode(code: MockCodeCheck.code),
        throwsOwner,
      );
      final community = await core.communities().openCommunity(communityId: id);
      await community.change(change: const CommunityChange.dissolve());
      // The user is verified: only the operation is tried again.
      await reauth.verifyCode(code: '');
      expect(core.session.value.phase, SessionPhase.signedOut);
    });

    test('of a key identity needs no more than its key', () async {
      final core = MockUsirApp(phone: MockPhone.keyIdentity());
      expect(await core.auth().deleteAccount(keepMessages: false), isNull);
      expect(core.session.value.phase, SessionPhase.signedOut);
      await expectLater(
        core.auth().logInWithMnemonic(
          server: 'usir.test',
          mnemonic: MockMnemonics.text(0),
        ),
        _throwsUsir('M_USER_DEACTIVATED', ErrorKind.forbidden),
      );
    });
  });

  test('a login service verifies with its own account only', () async {
    final core = MockUsirApp(phone: MockPhone.regular(loginIdentity: _google));
    final reauth = (await core.auth().deleteAccount(keepMessages: false))!;
    expect(reauth.identity(), _google);
    await expectLater(
      reauth.sendCode(),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    await reauth.startService();
    await expectLater(
      reauth.verifyWithService(idToken: 'other@example.org'),
      _throwsUsir('USIR_AUTH_REAUTH_WRONG_ACCOUNT', ErrorKind.forbidden),
    );
    // By the browser: its answer comes with a link.
    core.links['usir://oidc#state'] = const LinkTarget.loginCallback(
      email: 'me@example.org',
    );
    await core.openLink(
      link: 'usir://oidc#state',
      entry: const LinkEntry.opened(),
    );
    await reauth.verifyWithService();
    expect(core.session.value.phase, SessionPhase.signedOut);
  });

  group('the login passphrase', () {
    test('is set at once, and changed after a verification', () async {
      await withClock(Clock.fixed(DateTime(2026, 7)), () async {
        final core = MockUsirApp(phone: MockPhone.regular());
        final auth = core.auth();
        expect(
          await auth.loginGuard(),
          const LoginGuard(available: true, enabled: false, wrongAttempts: 0),
        );
        expect(await auth.removeLoginGuard(), isNull);
        for (final weak in ['short', 'aaaabbbb', '12345678']) {
          await expectLater(
            auth.setLoginGuard(passphrase: weak),
            _throwsUsir('M_WEAK_PASSWORD', ErrorKind.invalidInput),
          );
        }
        expect(await auth.setLoginGuard(passphrase: 'correct horse'), isNull);
        final set = await auth.loginGuard();
        expect(set.enabled, isTrue);
        expect(set.setAtMs, clock.now().millisecondsSinceEpoch);

        final change = (await auth.setLoginGuard(passphrase: 'other horse'))!;
        expect(core.phone.account!.loginGuard, 'correct horse');
        await change.sendCode();
        await change.verifyCode(code: MockCodeCheck.code);
        expect(core.phone.account!.loginGuard, 'other horse');

        final removal = (await auth.removeLoginGuard())!;
        await removal.sendCode();
        await removal.verifyCode(code: MockCodeCheck.code);
        expect((await auth.loginGuard()).enabled, isFalse);
      });
    });

    test('is not for accounts that log in without codes', () async {
      for (final phone in [
        MockPhone.keyIdentity(),
        MockPhone.regular(loginIdentity: _google),
      ]) {
        final auth = MockUsirApp(phone: phone).auth();
        expect((await auth.loginGuard()).available, isFalse);
        await expectLater(
          auth.setLoginGuard(passphrase: 'correct horse'),
          _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
        );
      }
    });

    test('stops a phone that is taking the account over', () async {
      final core = MockUsirApp(phone: MockPhone.regular());
      const newPhone = NewPhone(deviceId: 'MOCKNEWPHONEAAAA', name: 'Pixel');
      core.phone.showNewPhone(newPhone);
      expect(core.session.value.newPhone, newPhone);
      await core.auth().setLoginGuard(passphrase: 'correct horse');
      expect(core.session.value.newPhone, isNull);

      // And so does logging it out.
      core.phone.showNewPhone(newPhone);
      core.securityApi.deviceList.add(
        const AccountDevice(
          deviceId: 'MOCKNEWPHONEAAAA',
          thisPhone: false,
          takingOver: true,
          verified: false,
        ),
      );
      final reauth = await core.security().removeDevice(
        deviceId: newPhone.deviceId,
      );
      await reauth!.sendCode();
      await reauth.verifyCode(code: MockCodeCheck.code);
      expect(core.session.value.newPhone, isNull);
    });
  });

  group('a damaged archive', () {
    const whole = ArchiveState(damaged: false);
    const damaged = ArchiveState(damaged: true);

    test('needs an account', () async {
      final core = MockUsirApp();
      expect(await core.auth().archiveState().first, whole);
      await expectLater(
        (await core.auth().repairArchive()).wait(),
        _throwsNoSession,
      );
      await core.auth().markLossesSeen();
      expect(core.session.value.phase, SessionPhase.signedOut);
    });

    test('that cannot be opened brings the account back', () async {
      final phone = MockPhone.keyIdentity();
      final (session, key) = (phone.session.value, phone.key);
      final core = MockUsirApp(phone: phone);
      final auth = core.auth();
      phone.endSession(SessionReason.archiveDamaged);
      expect(await auth.archiveState().first, damaged);

      core.authApi.repairError = MockErrors.storageFull;
      await expectLater(
        (await auth.repairArchive()).wait(),
        _throwsUsir('USIR_ARCHIVE_STORAGE_FULL', ErrorKind.conflict),
      );
      expect(phone.session.value.phase, SessionPhase.archiveUnavailable);
      expect(await auth.archiveState().first, damaged);

      core.authApi.repairError = null;
      await (await auth.repairArchive()).wait();
      expect((phone.session.value, phone.key), (session, key));
      expect(await auth.archiveState().first, whole);
    });

    test('can be repaired while the account is in use', () async {
      final core = MockUsirApp(phone: MockPhone.regular());
      final (auth, session) = (core.auth(), core.session.value);
      const lost = ArchiveLosses(messages: 3, settings: false);
      core.phone.archive.value = damaged;
      core.authApi
        ..holdRepair = true
        ..losses = lost;
      final stopped = await auth.repairArchive();
      await stopped.cancel();
      await expectLater(
        stopped.wait(),
        _throwsUsir('USIR_CLIENT_CANCELLED', ErrorKind.cancelled),
      );
      expect(await auth.archiveState().first, damaged);

      final repair = await auth.repairArchive();
      core.authApi.repairs.last.finish();
      await repair.wait();
      expect(core.session.value, session);
      expect(
        await auth.archiveState().first,
        const ArchiveState(damaged: false, lost: lost),
      );
      await auth.markLossesSeen();
      expect(await auth.archiveState().first, whole);
    });

    test('can end the login', () async {
      final core = MockUsirApp(phone: MockPhone.regular());
      final userId = core.session.value.userId;
      core.phone.archive.value = damaged;
      core.authApi.repairEndsLogin = true;
      await (await core.auth().repairArchive()).wait();
      expect(
        core.session.value,
        SessionState(
          phase: SessionPhase.readOnly,
          userId: userId,
          reason: SessionReason.logInAgain,
        ),
      );
    });
  });

  test('what the server does not answer can be tried again', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    final reauth = (await core.auth().deleteAccount(keepMessages: false))!;
    core.phone.serverError = MockErrors.offline;
    final throwsOffline = _throwsUsir('USIR_CLIENT_NETWORK', ErrorKind.network);
    await expectLater(reauth.sendCode(), throwsOffline);
    await expectLater(core.auth().loginGuard(), throwsOffline);
    core.phone.serverError = null;
    await reauth.sendCode();
    core.phone.serverError = MockErrors.offline;
    await expectLater(
      reauth.verifyCode(code: MockCodeCheck.code),
      throwsOffline,
    );
    core.phone.serverError = null;
    await reauth.verifyCode(code: MockCodeCheck.code);
    expect(core.session.value.phase, SessionPhase.signedOut);
  });
}
