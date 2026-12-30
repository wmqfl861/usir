// SPDX-License-Identifier: AGPL-3.0-only

// The mock of SecurityApi keeps the account's security as
// core/usir-ffi/src/api/security.rs documents: what the app warns about,
// setting up recovery and starting over, the account's phones, the
// identities of contacts, and replacing the key of a key identity.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

const _password = 'correct horse battery';
const _bob = '@bob:hs2.usir.test';

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

final _throwsNotFound = _throwsUsir(
  'USIR_CLIENT_NOT_FOUND',
  ErrorKind.notFound,
);

final _throwsNoKeyIdentity = _throwsUsir(
  'USIR_SECURITY_NO_KEY_IDENTITY',
  ErrorKind.notFound,
);

final _throwsSuspended = _throwsUsir('M_USER_SUSPENDED', ErrorKind.forbidden);

const _thisPhone = AccountDevice(
  deviceId: 'THIS',
  thisPhone: true,
  takingOver: false,
  verified: true,
  lastSeenAtMs: 10,
);

AccountDevice _other(String id, int seen, {bool verified = true}) =>
    AccountDevice(
      deviceId: id,
      name: 'phone $id',
      thisPhone: false,
      takingOver: false,
      verified: verified,
      lastSeenAtMs: seen,
    );

TaskProgress _progress(String stage) =>
    TaskProgress(done: BigInt.one, stage: stage);

void main() {
  test('nothing is known without an account', () async {
    final security = MockUsirApp().security();
    final state = await security.securityState().first;
    expect(state.keyIdentity, isFalse);
    expect(state.encryption, EncryptionState.unknown);
    expect(state.recovery, RecoveryState.unknown);
    expect(state.keyReplacement, KeyReplacement.none);
    expect(state.alerts, isEmpty);
    expect(await security.ownLink().first, const OwnLink(showQrCode: false));
  });

  test('only the alerts that ask for nothing go away when read', () async {
    final core = MockUsirApp(phone: MockPhone.keyIdentity());
    core.phone.updateSecurity(alerts: SecurityAlert.values);
    for (final alert in SecurityAlert.values) {
      await core.security().dismissAlert(alert: alert);
    }
    expect(core.phone.security.value.alerts, [
      SecurityAlert.keyLeaked,
      SecurityAlert.identityReplaced,
      SecurityAlert.keyUnreadable,
      SecurityAlert.updateNeeded,
    ]);
  });

  test('a recovery secret ends the reminder of it', () async {
    for (final setUp in <Future<void> Function(MockSecurityApi)>[
      (security) => security.setRecovery(secret: _password),
      (security) async {
        await security.resetIdentity(secret: _password);
        await security.reauths.single.verified();
      },
    ]) {
      final core = MockUsirApp(phone: MockPhone.regular());
      core.phone.updateSecurity(alerts: [SecurityAlert.recoveryMissing]);
      await setUp(core.securityApi);
      expect(core.phone.security.value.recovery, RecoveryState.password);
      expect(core.phone.security.value.alerts, isEmpty);
    }
  });

  test('the QR code is not shown while its key is in doubt', () async {
    final core = MockUsirApp(phone: MockPhone.keyIdentity());
    final phone = core.phone;
    final seen = <OwnLink>[];
    final subscription = core.security().ownLink().listen(seen.add);
    addTearDown(subscription.cancel);
    phone.updateSecurity(alerts: [SecurityAlert.keyLeaked]);
    phone.updateSecurity(alerts: [SecurityAlert.oldKeyUsed]);
    phone.updateSecurity(keyReplacement: KeyReplacement.prepared);
    phone.updateSecurity(keyReplacement: KeyReplacement.underWay);
    phone.updateSecurity(keyReplacement: KeyReplacement.none);
    phone.updateSecurity(
      encryption: EncryptionState.notHeld,
      alerts: [SecurityAlert.identityReplaced],
    );
    await pumpEventQueue();
    expect(seen.map((own) => own.showQrCode), [
      true,
      false,
      true,
      false,
      true,
      false,
    ]);
    expect(seen.first.link, contains(phone.session.value.userId!));
    // Copying the link stays possible until the key in it is on its way out,
    // or the identity is gone.
    expect(seen[1].link, seen.first.link);
    expect(seen[3].link, isNull);
    expect(seen.last.link, isNull);
  });

  test('passwords have 12 characters that are not too alike', () {
    final security = MockUsirApp().security();
    NewPasswordCheck check(String password) =>
        security.checkNewPassword(password: password);
    expect(check('  short       '), NewPasswordCheck.tooShort);
    expect(check('12345678901'), NewPasswordCheck.tooShort);
    expect(check('123456789012'), NewPasswordCheck.tooSimple);
    expect(check('٢٠٢٦١٢٢٣٠٩٣٠'), NewPasswordCheck.tooSimple);
    expect(check('abababababab'), NewPasswordCheck.tooSimple);
    expect(check('abababababac'), NewPasswordCheck.fine);
    expect(check('一二三四五六七八九十百千'), NewPasswordCheck.fine);
    final generated = security.generatePassword();
    expect(check(generated), NewPasswordCheck.fine);
    expect(security.generatePassword(), isNot(generated));
  });

  test('a regular account sets up a recovery key or a password', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    final security = core.security();
    RecoveryState recovery() => core.phone.security.value.recovery;
    expect(recovery(), RecoveryState.missing);
    await expectLater(
      security.setRecovery(secret: '000000000000'),
      _throwsUsir('USIR_SECURITY_PASSWORD_WEAK', ErrorKind.invalidInput),
    );
    await security.setRecovery(secret: _password);
    expect(recovery(), RecoveryState.password);
    // Another one replaces it, and nobody asks for the one before.
    final key = security.generateRecoveryKey();
    await security.setRecovery(secret: key.replaceAll(' ', ''));
    expect(recovery(), RecoveryState.key);

    final newPhone = MockUsirApp(
      phone: MockPhone.regular(encryption: EncryptionState.notHeld),
    );
    await expectLater(
      newPhone.security().setRecovery(secret: _password),
      _throwsUsir('USIR_SECURITY_CROSS_SIGNING_NOT_HELD', ErrorKind.conflict),
    );
    final keyIdentity = MockUsirApp(phone: MockPhone.keyIdentity());
    await expectLater(
      keyIdentity.security().setRecovery(secret: _password),
      _throwsUsir('USIR_CLIENT_UNSUPPORTED', ErrorKind.unsupported),
    );
  });

  test('starting over takes a new recovery secret and the user', () async {
    final core = MockUsirApp(
      phone: MockPhone.regular(
        encryption: EncryptionState.notHeld,
        recovery: RecoveryState.password,
        recoverySecret: _password,
      ),
      security: MockSecurityApi(devices: [_thisPhone, _other('OLD', 5)]),
    );
    core.phone.updateSecurity(alerts: [SecurityAlert.identityReplaced]);
    final security = core.security();
    await expectLater(
      security.resetIdentity(),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    // The present one would bring the old identity back.
    await expectLater(
      security.resetIdentity(secret: _password),
      _throwsUsir(
        'USIR_SECURITY_RECOVERY_SECRET_REUSED',
        ErrorKind.invalidInput,
      ),
    );
    await expectLater(
      security.resetIdentity(secret: 'short'),
      _throwsUsir('USIR_SECURITY_PASSWORD_WEAK', ErrorKind.invalidInput),
    );
    final before = await security.ownLink().first;
    final reauth = await security.resetIdentity(
      secret: 'another horse battery',
    );
    expect(reauth, same(core.securityApi.reauths.single));
    // Nothing happens before the user is verified.
    var state = core.phone.security.value;
    expect(state.encryption, EncryptionState.notHeld);
    await core.securityApi.reauths.single.verified();
    state = core.phone.security.value;
    expect(state.encryption, EncryptionState.ready);
    expect(state.recovery, RecoveryState.password);
    expect(state.alerts, isEmpty);
    expect((await security.ownLink().first).link, isNot(before.link));
    // The other phones hold the identity from before.
    expect((await security.devices()).map((d) => d.verified), [true, false]);

    // The key of a key identity signs for it, and opens it.
    final keyIdentity = MockUsirApp(phone: MockPhone.keyIdentity());
    await expectLater(
      keyIdentity.security().resetIdentity(secret: _password),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    expect(await keyIdentity.security().resetIdentity(), isNull);
    expect(keyIdentity.phone.encryptionIdentity, 2);
  });

  test('a recovery password of before does not come back', () async {
    const second = 'a kite above the harbour', typed = 'from elsewhere, maybe';
    final core = MockUsirApp(phone: MockPhone.regular());
    final security = core.security();
    // Two that take turns are as good as any while nothing was reset.
    for (final secret in [_password, second, _password, second]) {
      await security.setRecovery(secret: secret);
    }

    // A new phone knows them by the present one, and what did not work.
    await core.auth().logOut(keepMessages: false);
    expect(core.phone.knownSecrets, isEmpty);
    await core.auth().sendLoginCode(
      server: 'usir.test',
      to: switch (MockPhone.defaultIdentity) {
        LoginIdentity_Email(:final address) => CodeAddress.email(
          address: address,
        ),
        _ => throw StateError('the mock logs in with an email address'),
      },
    );
    await core.auth().logInWithCode(code: MockCodeCheck.code);
    await expectLater(
      core.backup().restoreFromServer(secret: typed),
      _throwsUsir('USIR_MATRIX_RECOVERY_SECRET_WRONG', ErrorKind.invalidInput),
    );
    await (await core.backup().restoreFromServer(secret: second)).wait();
    final isReused = _throwsUsir(
      'USIR_SECURITY_RECOVERY_SECRET_REUSED',
      ErrorKind.invalidInput,
    );
    const before = [_password, second, typed];
    for (final secret in before) {
      await expectLater(security.resetIdentity(secret: secret), isReused);
    }

    const next = 'another horse battery';
    await security.resetIdentity(secret: next);
    await core.securityApi.reauths.single.verified();
    for (final secret in before) {
      await expectLater(security.setRecovery(secret: secret), isReused);
    }
    await security.setRecovery(secret: next);
  });

  test('a suspended account stays logged in', () async {
    const other = NewPhone(deviceId: 'NEW', name: 'Galaxy S26');
    final core = MockUsirApp(phone: MockPhone.regular());
    final phone = core.phone..showNewPhone(other);
    final before = phone.session.value;
    final suspension = MockPhone.suspension(
      reason: ReportReason.spam,
      message: 'why',
    );
    phone.suspend(suspension);
    expect(
      phone.session.value,
      SessionState(
        phase: SessionPhase.readOnly,
        userId: before.userId,
        reason: SessionReason.accountSuspended,
        newPhone: other,
        suspension: suspension,
      ),
    );
    phone.showNewPhone(null);
    expect(phone.session.value.suspension, suspension);

    // The server refuses what others would see of it, and nothing else.
    final security = core.securityApi;
    await security.setRecovery(secret: _password);
    await security.resetIdentity(secret: 'another horse battery');
    await security.reauths.single.verified();
    await expectLater(core.settings().setName(name: 'x'), _throwsSuspended);
    await expectLater(core.settings().setAvatar(), _throwsSuspended);

    phone
      ..showNewPhone(other)
      ..suspend(null);
    expect(phone.session.value, before);
    await core.settings().setName(name: 'x');
    phone.suspend(suspension);
    await core.auth().logOut(keepMessages: true);
    expect(phone.session.value.reason, SessionReason.loggedOut);
    expect(phone.session.value.suspension, isNull);
  });

  test('the operator may close a suspended account', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    final phone = core.phone;
    final userId = phone.session.value.userId!;
    final suspension = MockPhone.suspension(message: 'why');
    SessionState over(SessionReason reason, [AccountSuspension? said]) =>
        SessionState(
          phase: SessionPhase.readOnly,
          userId: userId,
          reason: reason,
          suspension: said,
        );
    phone
      ..suspend(suspension)
      ..endSession(SessionReason.accountStopped);
    final stopped = over(SessionReason.accountStopped, suspension);
    expect(phone.session.value, stopped);
    // Logging out does not bring it back, and logging in tells for certain.
    await core.auth().logOut(keepMessages: true);
    expect(phone.session.value, stopped);
    phone.deactivated.add(userId);
    await core.auth().sendLoginCode(
      server: 'usir.test',
      to: const CodeAddress.email(address: 'me@example.org'),
    );
    await expectLater(
      core.auth().logInWithCode(code: MockCodeCheck.code),
      _throwsUsir('M_USER_DEACTIVATED', ErrorKind.forbidden),
    );
    final gone = over(SessionReason.accountGone, suspension);
    expect(phone.session.value, gone);
    await core.auth().logOut(keepMessages: true);
    expect(phone.session.value, gone);
    // There is nothing left to delete at the server.
    expect(await core.auth().deleteAccount(keepMessages: false), isNull);
    expect(phone.session.value.phase, SessionPhase.signedOut);

    // Where the operator is none of the reasons, nobody hears of it.
    phone
      ..suspend(null)
      ..endSession(SessionReason.deviceGone);
    expect(phone.session.value.suspension, isNull);
  });

  test('a suspended key identity keeps its encryption', () async {
    final core = MockUsirApp(phone: MockPhone.keyIdentity());
    core.phone.suspend(MockPhone.suspension());
    await expectLater(core.security().resetIdentity(), _throwsSuspended);
    core.phone.suspend(null);
    await core.security().resetIdentity();
  });

  test('only a new key helps when somebody has the key', () async {
    final leaked = MockPhone.keyIdentity()
      ..updateSecurity(alerts: [SecurityAlert.keyLeaked]);
    final replaced = MockPhone.keyIdentity(key: 1);
    replaced.serverKeys[replaced.session.value.userId!] = [0, 1];
    for (final phone in [leaked, replaced]) {
      await expectLater(
        MockUsirApp(phone: phone).security().resetIdentity(),
        _throwsUsir('USIR_CLIENT_UNSUPPORTED', ErrorKind.unsupported),
      );
      expect(phone.encryptionIdentity, 1);
    }
  });

  test('lists the phones and logs others out', () async {
    final devices = [_other('A', 3), _thisPhone, _other('B', 7)];
    final core = MockUsirApp(
      phone: MockPhone.regular(),
      security: MockSecurityApi(devices: devices),
    );
    final security = core.security();
    Future<List<String>> ids() async => [
      for (final device in await security.devices()) device.deviceId,
    ];
    expect(await ids(), ['THIS', 'B', 'A']);
    await expectLater(
      security.removeDevice(deviceId: 'THIS'),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    await expectLater(security.removeDevice(deviceId: 'gone'), _throwsNotFound);
    expect(await security.removeDevice(deviceId: 'A'), isNotNull);
    expect(await ids(), ['THIS', 'B', 'A']);
    await core.securityApi.reauths.single.verified();
    expect(await ids(), ['THIS', 'B']);

    final keyIdentity = MockUsirApp(
      phone: MockPhone.keyIdentity(),
      security: MockSecurityApi(devices: devices),
    );
    expect(await keyIdentity.security().removeDevice(deviceId: 'A'), isNull);
    expect(await keyIdentity.security().devices(), hasLength(2));
    keyIdentity.phone.serverError = MockErrors.offline;
    await expectLater(
      keyIdentity.security().devices(),
      _throwsUsir('USIR_CLIENT_NETWORK', ErrorKind.network),
    );
  });

  test('a new phone is verified by the old one', () async {
    final core = MockUsirApp(
      phone: MockPhone.regular(encryption: EncryptionState.notHeld),
    );
    await expectLater(core.security().startVerification(), _throwsNotFound);
    core.securityApi.deviceList.addAll([_thisPhone, _other('OLD', 5)]);

    final verification = await core.security().startVerification();
    final states = <VerificationState>[];
    final ended = verification.states().forEach(states.add);
    await expectLater(
      verification.confirm(same: true),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    final other = core.securityApi.verifications.single;
    other.accept();
    await verification.confirm(same: true);
    expect(core.phone.security.value.encryption, EncryptionState.notHeld);
    other.confirmOnOther();
    // The stream ends with the last state.
    await ended;
    expect(states, const [
      VerificationState.waiting(),
      VerificationState.compare(emoji: MockDeviceVerification.emoji),
      VerificationState.waitingForOther(),
      VerificationState.done(),
    ]);
    expect(core.phone.security.value.encryption, EncryptionState.ready);
    expect(await verification.states().toList(), const [
      VerificationState.done(),
    ]);
  });

  test('different emoji end it on both phones', () async {
    final core = MockUsirApp(
      phone: MockPhone.regular(encryption: EncryptionState.notHeld),
      security: MockSecurityApi(devices: [_thisPhone, _other('OLD', 5)]),
    );
    final here = await core.security().startVerification();
    core.securityApi.verifications.last.accept();
    await here.confirm(same: false);
    expect(
      await here.states().last,
      const VerificationState.ended(differed: true),
    );

    final there = await core.security().startVerification();
    core.securityApi.verifications.last
      ..accept()
      ..end(differed: true);
    expect(
      await there.states().last,
      const VerificationState.ended(differed: true),
    );

    // Dropping the object cancels it.
    final dropped = await core.security().startVerification();
    final last = dropped.states().last;
    dropped.dispose();
    expect(await last, const VerificationState.ended(differed: false));
    expect(core.phone.security.value.encryption, EncryptionState.notHeld);
  });

  test('the old phone answers the request of the new one', () async {
    const request = VerificationRequest(
      requestId: 'r1',
      deviceId: 'NEW',
      deviceName: 'phone NEW',
    );
    final core = MockUsirApp(
      phone: MockPhone.regular(),
      security: MockSecurityApi(
        devices: [_thisPhone, _other('NEW', 9, verified: false)],
      ),
    );
    final security = core.security();
    expect(await security.verificationRequests().first, isEmpty);
    core.securityApi.verificationRequested(request);
    expect(await security.verificationRequests().first, [request]);
    await security.declineVerification(requestId: 'r1');
    expect(await security.verificationRequests().first, isEmpty);
    await expectLater(
      security.acceptVerification(requestId: 'r1'),
      _throwsNotFound,
    );

    core.securityApi.verificationRequested(request);
    final verification = await security.acceptVerification(requestId: 'r1');
    expect(await security.verificationRequests().first, isEmpty);
    // The user confirmed on the new phone first.
    core.securityApi.verifications.single.confirmOnOther();
    await verification.confirm(same: true);
    expect(await verification.states().last, const VerificationState.done());
    expect((await security.devices()).last.verified, isTrue);
  });

  test('a changed contact is confirmed as it was shown', () async {
    const contact = ContactRef.member(communityId: 'reading', memberId: 'm1');
    ContactIdentity changed(String shown) => ContactIdentity(
      kind: AccountKind.regular,
      state: const ContactIdentityState.changed(
        change: IdentityChange.reset(),
        wasVerifiedInPerson: true,
      ),
      verifiedInPerson: false,
      linkMismatch: false,
      notAsScanned: false,
      shown: shown,
    );
    final core = MockUsirApp(
      phone: MockPhone.regular(),
      security: MockSecurityApi(contacts: {contact: changed('first')}),
    );
    final security = core.security();
    final seen = await security.contactIdentity(contact: contact);
    // It changed once more while the user was looking.
    core.securityApi.contacts[contact] = changed('second');
    await expectLater(
      security.confirmContact(contact: contact, shown: seen.shown!),
      _throwsUsir('USIR_SECURITY_CHECK_CHANGED', ErrorKind.conflict),
    );
    final confirmed = await security.confirmContact(
      contact: contact,
      shown: 'second',
    );
    expect(confirmed.state, const ContactIdentityState.fine());
    expect(confirmed.verifiedInPerson, isFalse);
    expect(await security.contactIdentity(contact: contact), confirmed);
    await expectLater(
      security.confirmContact(contact: contact, shown: 'second'),
      _throwsUsir('USIR_SECURITY_NOT_CONFIRMABLE', ErrorKind.conflict),
    );
    await expectLater(
      security.contactIdentity(contact: const ContactRef.chat(chatId: 'none')),
      _throwsNotFound,
    );
  });

  test('a link that names another identity is told apart', () async {
    const contact = ContactRef.user(userId: _bob);
    final core = MockUsirApp(
      phone: MockPhone.regular(),
      security: MockSecurityApi(
        contacts: {
          contact: const ContactIdentity(
            userId: _bob,
            kind: AccountKind.regular,
            state: ContactIdentityState.fine(),
            verifiedInPerson: false,
            linkMismatch: false,
            notAsScanned: false,
          ),
        },
      ),
    );
    core.securityApi.mismatchedLinks.add('old link');
    Future<bool> mismatch(String? link) async =>
        (await core.security().contactIdentity(
          contact: contact,
          link: link,
        )).linkMismatch;
    expect(await mismatch(null), isFalse);
    expect(await mismatch('new link'), isFalse);
    expect(await mismatch('old link'), isTrue);
  });

  test('a scan that did not fit is remembered', () async {
    const contact = ContactRef.chat(chatId: 'chat-1');
    const reset = ContactIdentityState.changed(
      change: IdentityChange.reset(),
      wasVerifiedInPerson: false,
    );
    const updating = ContactIdentityState.updating();
    ContactIdentityState notAsScanned({required bool verified}) =>
        ContactIdentityState.changed(
          change: const IdentityChange.notAsScanned(),
          wasVerifiedInPerson: verified,
        );
    for (final (before, after, canConfirm) in [
      (const ContactIdentityState.fine(), notAsScanned(verified: true), true),
      (
        const ContactIdentityState.unconfirmed(),
        notAsScanned(verified: false),
        true,
      ),
      // What else is wrong stays so.
      (reset, reset, true),
      (updating, updating, false),
    ]) {
      final core = MockUsirApp(
        phone: MockPhone.regular(),
        security: MockSecurityApi(
          contacts: {
            contact: ContactIdentity(
              userId: _bob,
              kind: AccountKind.regular,
              state: before,
              verifiedInPerson: before == const ContactIdentityState.fine(),
              linkMismatch: false,
              notAsScanned: false,
              shown: before == reset ? 'now' : null,
            ),
          },
        ),
      );
      core.securityApi.impostors.add(_bob);
      expect(
        () => core.securityApi.verifyInPerson(_bob),
        _throwsUsir('USIR_SECURITY_IN_PERSON_MISMATCH', ErrorKind.conflict),
      );
      final security = core.security();
      final seen = await security.contactIdentity(contact: contact);
      expect(seen.notAsScanned, isTrue);
      expect(seen.verifiedInPerson, isFalse);
      expect(seen.state, after);
      expect(seen.shown != null, canConfirm, reason: '$before');
      if (seen.shown case final shown?) {
        final now = await security.confirmContact(
          contact: contact,
          shown: shown,
        );
        expect(now.notAsScanned, isFalse);
        expect(now.state, const ContactIdentityState.fine());
      }
    }
  });

  test('an app that is too old verifies nobody in person', () async {
    const chat = ContactRef.chat(chatId: 'chat-1');
    ContactIdentity warning(WarningReason reason) => ContactIdentity(
      userId: _bob,
      kind: AccountKind.keyIdentity,
      state: ContactIdentityState.warning(reason: reason),
      verifiedInPerson: false,
      linkMismatch: false,
      notAsScanned: false,
    );
    final core = MockUsirApp(
      phone: MockPhone.regular(),
      security: MockSecurityApi(
        contacts: {chat: warning(WarningReason.updateNeeded)},
      ),
      links: {
        'usir://u#bob': const LinkTarget.user(
          userId: _bob,
          serverName: 'usir.test',
          askFirst: false,
        ),
      },
    );
    Future<LinkTarget> scan() => core.openLink(
      link: 'usir://u#bob',
      entry: const LinkEntry.inPersonScan(contact: chat),
    );
    await expectLater(
      scan(),
      _throwsUsir('USIR_LINK_NEWER_VERSION', ErrorKind.unsupported),
    );
    expect(core.securityApi.contacts[chat]!.verifiedInPerson, isFalse);

    // The updated app reads what the servers show.
    core.securityApi.contacts[chat] = warning(WarningReason.keyLeaked);
    await scan();
    expect(core.securityApi.contacts[chat]!.verifiedInPerson, isTrue);
  });

  test('checks the backups of the key', () async {
    final core = MockUsirApp(phone: MockPhone.keyIdentity(key: 2));
    final phone = core.phone;
    phone.serverKeys[phone.session.value.userId!] = [1, 2];
    final security = core.security();
    Future<KeyBackupCheck> words(int key) =>
        security.checkMnemonicBackup(mnemonic: MockMnemonics.text(key));
    expect(await words(2), KeyBackupCheck.current);
    expect(await words(1), KeyBackupCheck.earlier);
    expect(await words(0), KeyBackupCheck.other);

    // The backup of the new key is good before it is in place.
    final next = await security.prepareKeyReplacement(
      language: MnemonicLanguage.english,
    ) as MockNewKey;
    expect(await words(next.key), KeyBackupCheck.next);
    expect(await words(2), KeyBackupCheck.current);
    await next.saveKeyFile(path: '/tmp/next', password: _password);
    await expectLater(
      security.checkMnemonicBackup(mnemonic: 'able'),
      _throwsUsir('USIR_SECURITY_MNEMONIC_WORD_COUNT', ErrorKind.invalidInput),
    );

    await security.saveKeyFile(path: '/tmp/key', password: _password);
    Future<KeyBackupCheck> file(String path) =>
        security.checkKeyFile(path: path, password: _password);
    expect(await file('/tmp/key'), KeyBackupCheck.current);
    expect(await file('/tmp/next'), KeyBackupCheck.next);
    await expectLater(file('/tmp/none'), _throwsNotFound);

    final regular = MockUsirApp(phone: MockPhone.regular()).security();
    await expectLater(
      regular.checkMnemonicBackup(mnemonic: MockMnemonics.text(2)),
      _throwsNoKeyIdentity,
    );
    await expectLater(
      regular.checkKeyFile(path: '/tmp/key', password: _password),
      _throwsNoKeyIdentity,
    );
    await expectLater(
      regular.saveKeyFile(path: '/tmp/key', password: _password),
      _throwsNoKeyIdentity,
    );
  });

  test('a backup file without a key is no backup of it', () async {
    final core = MockUsirApp(phone: MockPhone.keyIdentity());
    core.phone.files['/tmp/regular'] = const MockBackup(
      userId: _bob,
      password: _password,
    );
    await expectLater(
      core.security().checkKeyFile(path: '/tmp/regular', password: _password),
      _throwsUsir('USIR_BACKUP_NO_KEY', ErrorKind.notFound),
    );
  });

  group('replacing the key', () {
    late MockUsirApp core;
    late SecurityApi security;
    late MockPhone phone;
    setUp(() {
      core = MockUsirApp(
        phone: MockPhone.keyIdentity(),
        security: MockSecurityApi(devices: [_thisPhone, _other('B', 1)]),
      );
      security = core.security();
      phone = core.phone;
      phone.updateSecurity(alerts: [SecurityAlert.keyLeaked]);
    });

    KeyReplacement state() => phone.security.value.keyReplacement;

    Future<MockNewKey> prepare({bool backedUp = true}) async {
      final key = await security.prepareKeyReplacement(
        language: MnemonicLanguage.chineseSimplified,
      ) as MockNewKey;
      if (backedUp) await key.answerQuiz(words: key.quizAnswer);
      return key;
    }

    test('is prepared, backed up and put in place', () async {
      await expectLater(security.replaceKey(), _throwsNotFound);
      expect(await security.newKey(), isNull);
      final key = await prepare(backedUp: false);
      expect(state(), KeyReplacement.prepared);
      expect(key.userId(), phone.session.value.userId);
      expect(await key.words(), contains('水'));
      expect(await security.newKey(), same(key));
      await expectLater(
        prepare(),
        _throwsUsir('USIR_SECURITY_KEY_IDENTITY_EXISTS', ErrorKind.conflict),
      );
      await expectLater(
        security.replaceKey(),
        _throwsUsir('USIR_SECURITY_BACKUP_UNCHECKED', ErrorKind.conflict),
      );
      await key.answerQuiz(words: key.quizAnswer);

      final states = <KeyReplacement>{};
      final subscription = security.securityState().listen(
        (state) => states.add(state.keyReplacement),
      );
      addTearDown(subscription.cancel);
      final task = await security.replaceKey();
      final stages = task.progress().map((p) => p.stage).toList();
      await task.wait();
      expect((await stages).last, 'messages');
      await pumpEventQueue();
      expect(states, [
        KeyReplacement.prepared,
        KeyReplacement.underWay,
        KeyReplacement.none,
      ]);
      // The old key is no secret any more, and that is over.
      expect(phone.security.value.alerts, [SecurityAlert.keyReplaced]);
      await security.dismissAlert(alert: SecurityAlert.keyReplaced);
      expect(phone.security.value.alerts, isEmpty);
      expect(await security.newKey(), isNull);
      expect(await security.devices(), [_thisPhone]);
      expect(
        await security.checkMnemonicBackup(mnemonic: MockMnemonics.text(0)),
        KeyBackupCheck.earlier,
      );
      expect(
        await security.checkMnemonicBackup(
          mnemonic: MockMnemonics.text(key.key),
        ),
        KeyBackupCheck.current,
      );
    });

    test('can be dropped until the server was told', () async {
      await prepare();
      await security.discardNewKey();
      expect(state(), KeyReplacement.none);
      expect(await security.newKey(), isNull);
      await security.discardNewKey();

      core.securityApi.holdKeyReplacement = true;
      await prepare();
      var task = await security.replaceKey();
      await task.cancel();
      await expectLater(
        task.wait(),
        _throwsUsir('USIR_CLIENT_CANCELLED', ErrorKind.cancelled),
      );
      expect(state(), KeyReplacement.prepared);

      // The server was told: it stays under way and goes on later.
      task = await security.replaceKey();
      core.securityApi.keyReplacementTask!.report(_progress('submit'));
      await pumpEventQueue();
      core.securityApi.keyReplacementTask!.finish(MockErrors.offline);
      await expectLater(
        task.wait(),
        _throwsUsir('USIR_CLIENT_NETWORK', ErrorKind.network),
      );
      expect(state(), KeyReplacement.underWay);
      final underWay = _throwsUsir(
        'USIR_MATRIX_KEY_ROTATION_UNDER_WAY',
        ErrorKind.unavailable,
      );
      await expectLater(security.discardNewKey(), underWay);
      await expectLater(prepare(), underWay);
      await expectLater(
        core.backup().exportBackup(
          path: '/tmp/b',
          password: _password,
          withFiles: true,
        ),
        underWay,
      );
      await expectLater(core.backup().backupHasKeys(), underWay);
      core.securityApi.holdKeyReplacement = false;
      await (await security.replaceKey()).wait();
      expect(state(), KeyReplacement.none);
    });

    test('goes with the old key when the user logs out', () async {
      final auth = core.auth();
      await prepare();
      // The keys stay when the server ends the login.
      phone.endSession(SessionReason.logInAgain);
      await auth.logInAgainWithKey();
      expect(state(), KeyReplacement.prepared);
      expect(await security.newKey(), isNotNull);

      await auth.logOut(keepMessages: true);
      await auth.logInWithMnemonic(
        server: 'usir.test',
        mnemonic: MockMnemonics.text(0),
      );
      expect(state(), KeyReplacement.none);
      expect(await security.newKey(), isNull);
    });

    test('can only be dropped once the phone has lost the new key', () async {
      await prepare();
      core.securityApi.newKeyIsLost = true;
      final unreadable = _throwsUsir(
        'USIR_SECURITY_KEY_IDENTITY_UNREADABLE',
        ErrorKind.internal,
      );
      await expectLater(security.newKey(), unreadable);
      final task = await security.replaceKey();
      await expectLater(task.wait(), unreadable);
      expect(state(), KeyReplacement.prepared);
      await security.discardNewKey();
      expect(state(), KeyReplacement.none);
      expect(await security.newKey(), isNull);
    });

    test('goes on without the user, who hears of it', () async {
      final next = await prepare();
      core.securityApi.holdKeyReplacement = true;
      final task = await security.replaceKey();
      expect(state(), KeyReplacement.prepared);
      core.securityApi.keyReplacementTask!.report(_progress('submit'));
      await pumpEventQueue();
      core.securityApi.keyReplacementTask!.finish(MockErrors.offline);
      await expectLater(task.wait(), throwsA(MockErrors.offline));
      expect(phone.security.value.encryption, EncryptionState.settingUp);

      core.securityApi.goOnReplacingKey();
      expect(phone.key, next.key);
      expect(phone.security.value.encryption, EncryptionState.ready);
      expect(state(), KeyReplacement.none);
      expect(phone.security.value.alerts, [SecurityAlert.keyReplaced]);
      await expectLater(security.replaceKey(), _throwsNotFound);
    });

    test('goes on while the account is suspended', () async {
      phone.suspend(MockPhone.suspension());
      await prepare();
      await (await security.replaceKey()).wait();
      expect(state(), KeyReplacement.none);
    });

    test('is for key identities', () async {
      final regular = MockUsirApp(phone: MockPhone.regular()).security();
      await expectLater(
        regular.prepareKeyReplacement(language: MnemonicLanguage.english),
        _throwsNoKeyIdentity,
      );
    });
  });
}
