// SPDX-License-Identifier: AGPL-3.0-only

// The mock of BackupApi writes, opens and imports backup files, moves to a
// new phone and restores from the server as
// core/usir-ffi/src/api/backup.rs documents: only the user's own files can
// be imported, any other one can only be read.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

const _password = 'correct horse battery';
const _path = '/tmp/backup';

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

final _throwsNotOwn = _throwsUsir('USIR_BACKUP_NOT_OWN', ErrorKind.forbidden);
final _throwsInvalid = _throwsUsir(
  'USIR_CLIENT_INVALID_INPUT',
  ErrorKind.invalidInput,
);

/// Exports the account of [phone] to [_path].
Future<MockPhone> _exported(MockPhone phone) async {
  final task = await MockUsirApp(phone: phone)
      .backup()
      .exportBackup(path: _path, password: _password, withFiles: true);
  await task.wait();
  return phone;
}

Future<BackupFile> _open(MockUsirApp core, {String path = _path}) =>
    core.backup().openBackup(path: path, password: _password);

void main() {
  test('writes a file that this account can import again', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    final backup = core.backup();
    await expectLater(
      backup.exportBackup(path: _path, password: 'short', withFiles: true),
      _throwsUsir('USIR_SECURITY_PASSWORD_WEAK', ErrorKind.invalidInput),
    );
    final export = await backup.exportBackup(
      path: _path,
      password: _password,
      withFiles: true,
    );
    final progress = export.progress().toList();
    expect(await export.wait(), mockTransferReport);
    expect(await progress, isNotEmpty);

    await expectLater(
      backup.openBackup(path: '/tmp/none', password: _password),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await expectLater(
      backup.openBackup(path: _path, password: 'something else'),
      _throwsUsir('USIR_BACKUP_WRONG_PASSWORD', ErrorKind.invalidInput),
    );
    final file = await _open(core);
    final info = file.info();
    expect(info.userId, core.session.value.userId);
    expect(info.keyFile, isFalse);
    expect(info.origin, BackupOrigin.own);
    expect(info.canLogIn, isFalse);

    // On the new phone it brings the encryption identity over.
    core.phone.updateSecurity(encryption: EncryptionState.notHeld);
    final import = await file.importIntoAccount(acceptDamaged: false);
    expect((await import.wait()).messages, mockTransferReport.messages);
    expect(core.phone.security.value.encryption, EncryptionState.ready);
  });

  test('leaves the pictures out when there is no space for them', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    core.backupApi.lacksSpaceForFiles = true;
    Future<TransferReport> export({required bool withFiles}) async {
      final task = await core.backup().exportBackup(
        path: _path,
        password: _password,
        withFiles: withFiles,
      );
      return task.wait();
    }

    final full = throwsA(MockBackupErrors.filesDoNotFit);
    await expectLater(export(withFiles: true), full);
    expect(core.phone.files, isEmpty);
    expect((await export(withFiles: false)).files, 0);
    final file = await _open(core);
    final import = await file.importIntoAccount(acceptDamaged: false);
    final report = await import.wait();
    expect((report.messages, report.files), (mockTransferReport.messages, 0));
  });

  test('everything else is there when the pictures do not fit', () async {
    final core = MockUsirApp(
      phone: MockPhone.regular(encryption: EncryptionState.notHeld),
    );
    core.phone.files[_path] = MockBackup(
      userId: core.phone.session.value.userId!,
      password: _password,
    );
    core.backupApi.lacksSpaceForFiles = true;
    final file = await _open(core);
    Future<TransferReport> import() async =>
        (await file.importIntoAccount(acceptDamaged: false)).wait();
    await expectLater(import(), throwsA(MockBackupErrors.filesDoNotFit));
    expect(core.phone.security.value.encryption, EncryptionState.ready);

    core.backupApi.lacksSpaceForFiles = false;
    expect((await import()).files, mockTransferReport.files);
  });

  test('there has to be an account to write', () async {
    final backup = MockUsirApp(phone: MockPhone()).backup();
    final noSession = _throwsUsir(
      'USIR_CLIENT_NO_SESSION',
      ErrorKind.unauthorized,
    );
    await expectLater(
      backup.exportBackup(path: _path, password: _password, withFiles: true),
      noSession,
    );
    await expectLater(backup.backupHasKeys(), noSession);
  });

  test('says why a file does not open', () async {
    for (final (error, code, kind) in [
      (
        MockBackupErrors.notABackup,
        'USIR_BACKUP_NOT_A_BACKUP',
        ErrorKind.invalidInput,
      ),
      (
        MockBackupErrors.malformed,
        'USIR_BACKUP_MALFORMED',
        ErrorKind.invalidInput,
      ),
      (
        MockBackupErrors.newerFormat,
        'USIR_BACKUP_NEWER_FORMAT',
        ErrorKind.unsupported,
      ),
    ]) {
      final core = MockUsirApp(
        phone: MockPhone(
          files: {
            _path: MockBackup(
              userId: '@a:usir.test',
              password: _password,
              openError: error,
            ),
          },
        ),
      );
      await expectLater(_open(core), _throwsUsir(code, kind));
    }
  });

  test('only the own files can be imported', () async {
    final files = (await _exported(MockPhone.regular())).files;
    // No account, another account, and one that started over since.
    for (final phone in [
      MockPhone(files: files),
      MockPhone.regular(userId: '@other:usir.test', files: files),
      MockPhone.regular(files: files)..encryptionIdentity = 2,
    ]) {
      final file = await _open(MockUsirApp(phone: phone));
      expect(file.info().origin, BackupOrigin.unknown);
      await expectLater(
        file.importIntoAccount(acceptDamaged: true),
        _throwsNotOwn,
      );
      final archive = await (await file.openReadOnly()).wait();
      expect(await archive.conversations(), hasLength(2));
    }

    // A file that was written without the encryption identity.
    final incomplete = await _exported(
      MockPhone.regular(encryption: EncryptionState.notHeld),
    );
    final file = await _open(MockUsirApp(phone: incomplete));
    expect(file.info().origin, BackupOrigin.unknown);
  });

  test('a key identity knows the files of its keys', () async {
    final files = (await _exported(MockPhone.keyIdentity(key: 1))).files;
    final phone = MockPhone.keyIdentity(key: 1, files: files);
    final core = MockUsirApp(phone: phone);
    final own = await _open(core);
    expect(own.info().origin, BackupOrigin.own);
    await (await own.importIntoAccount(acceptDamaged: false)).wait();

    // It replaced the key since: only messages, and unproven.
    phone.serverKeys[phone.session.value.userId]!.add(2);
    phone.key = 2;
    final file = await _open(core);
    expect(file.info().origin, BackupOrigin.beforeKeyReplacement);
    await (await file.importIntoAccount(acceptDamaged: false)).wait();
  });

  test('only a login tells whose file it is', () async {
    for (final (reason, origin) in const [
      (SessionReason.loggedOut, BackupOrigin.unknown),
      (SessionReason.logInAgain, BackupOrigin.unknown),
      (SessionReason.deviceGone, BackupOrigin.unknown),
      (SessionReason.accountStopped, BackupOrigin.unknown),
      (SessionReason.accountGone, BackupOrigin.unknown),
      (SessionReason.accountDeleted, BackupOrigin.unknown),
      // Still logged in, and importing sends nothing.
      (SessionReason.accountSuspended, BackupOrigin.own),
    ]) {
      final phone = await _exported(MockPhone.regular());
      phone.endSession(reason);
      expect(phone.session.value.phase, SessionPhase.readOnly);
      final file = await _open(MockUsirApp(phone: phone));
      expect(file.info().origin, origin, reason: '$reason');
    }
  });

  test('the server has to say whose it is on a phone without keys', () async {
    final files = (await _exported(MockPhone.regular())).files;
    final phone = MockPhone.regular(
      encryption: EncryptionState.notHeld,
      files: files,
    )..serverError = MockErrors.offline;
    final file = await _open(MockUsirApp(phone: phone));
    expect(file.info().origin, BackupOrigin.notChecked);
    await expectLater(
      file.importIntoAccount(acceptDamaged: false),
      _throwsNotOwn,
    );
    await expectLater(file.checkOrigin(), throwsA(MockErrors.offline));
    expect(file.info().origin, BackupOrigin.notChecked);
    phone.serverError = null;
    await file.checkOrigin();
    expect(file.info().origin, BackupOrigin.own);
    await (await file.importIntoAccount(acceptDamaged: false)).wait();

    // Each login has to tell anew.
    phone.endSession(SessionReason.loggedOut);
    expect(file.info().origin, BackupOrigin.unknown);
    await expectLater(file.checkOrigin(), throwsA(MockErrors.noSession));
    phone.signIn(phone.session.value.userId!);
    expect(file.info().origin, BackupOrigin.notChecked);
    await file.checkOrigin();
    expect(file.info().origin, BackupOrigin.own);
  });

  test('a damaged file is imported when the user accepts that', () async {
    final phone = MockPhone.regular();
    phone.files[_path] = MockBackup(
      userId: phone.session.value.userId!,
      password: _password,
      damaged: true,
      report: const TransferReport(
        conversations: 1,
        messages: 7,
        messageKeys: 0,
        files: 2,
        leftOut: 3,
        needsUpdate: false,
        unsent: 1,
        noMessageKeys: false,
      ),
    );
    final file = await _open(MockUsirApp(phone: phone));
    final task = await file.importIntoAccount(acceptDamaged: false);
    await expectLater(
      task.wait(),
      _throwsUsir('USIR_BACKUP_DAMAGED', ErrorKind.invalidInput),
    );
    final accepted = await file.importIntoAccount(acceptDamaged: true);
    expect((await accepted.wait()).leftOut, 3);
  });

  test('logs in with the key in a file', () async {
    final phone = await _exported(MockPhone.keyIdentity(key: 4));
    final userId = phone.session.value.userId!;
    phone.writeKeyFile('/tmp/key', _password, userId: userId, key: 4);
    final core = MockUsirApp(
      phone: MockPhone(files: phone.files, serverKeys: phone.serverKeys),
    );
    final file = await _open(core);
    expect(file.info().canLogIn, isTrue);
    expect(file.info().origin, BackupOrigin.unknown);
    expect((await _open(core, path: '/tmp/key')).info().keyFile, isTrue);
    await core.auth().createKeyIdentity(
      server: 'usir.test',
      language: MnemonicLanguage.english,
    );
    await expectLater(
      file.logIn(),
      _throwsUsir('USIR_SECURITY_KEY_IDENTITY_EXISTS', ErrorKind.conflict),
    );
    await core.auth().discardKeyIdentity();
    await file.logIn();
    expect(core.session.value.userId, userId);
    // The same object now offers to import the rest.
    expect(file.info().canLogIn, isFalse);
    expect(file.info().origin, BackupOrigin.own);

    core.phone.files[_path] = const MockBackup(
      userId: '@a:usir.test',
      password: _password,
    );
    await expectLater(
      (await _open(core)).logIn(),
      _throwsUsir('USIR_BACKUP_NO_KEY', ErrorKind.notFound),
    );
  });

  test('a file logs in again to the account whose messages are here', () async {
    final phone = await _exported(MockPhone.keyIdentity(key: 4));
    final userId = phone.session.value.userId!;
    final other = MockPhone.keyIdentity(key: 5);
    phone.serverKeys.addAll(other.serverKeys);
    phone.writeKeyFile(
      '/tmp/other',
      _password,
      userId: other.session.value.userId!,
      key: 5,
    );
    final core = MockUsirApp(phone: phone);
    final own = await _open(core);
    final others = await _open(core, path: '/tmp/other');
    expect(own.info().canLogIn, isFalse);

    phone.endSession(SessionReason.deviceGone);
    expect(own.info().canLogIn, isTrue);
    expect(others.info().canLogIn, isFalse);
    await expectLater(
      others.logIn(),
      _throwsUsir('USIR_LOGIN_OTHER_ACCOUNT', ErrorKind.conflict),
    );
    await own.logIn();
    expect(phone.session.value.phase, SessionPhase.signedIn);
    expect(phone.session.value.userId, userId);

    // Nor does it matter what became of the messages, unless a newer app
    // can still read them.
    phone.endSession(SessionReason.archiveTooNew);
    expect(own.info().canLogIn, isFalse);
    phone.endSession(SessionReason.archiveDamaged);
    expect(own.info().canLogIn, isTrue);
  });

  test('a read-only archive shows what is in the file', () async {
    final files = (await _exported(MockPhone.regular())).files;
    final core = MockUsirApp(phone: MockPhone(files: files));
    final task = await (await _open(core)).openReadOnly();
    final archive = await task.wait();
    await expectLater(
      task.wait(),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    expect(archive.info().origin, BackupOrigin.unknown);
    final [chat, channel] = await archive.conversations();
    expect(chat.kind, ArchivedKind.chat);
    expect(channel.communityName, isNotNull);
    final opened = await archive.openConversation(
      conversationId: chat.conversationId,
    );
    expect(
      await archive.openConversation(conversationId: chat.conversationId),
      same(opened),
    );
    expect((await opened.state().first).noSend, const NoSendReason.archive());
    await expectLater(
      archive.openConversation(conversationId: 'none'),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );

    // The copy holds no keys, so nobody can import it.
    Future<TransferReport> export({required bool withFiles}) async {
      final task = await archive.exportAgain(
        path: '/tmp/copy',
        password: _password,
        withFiles: withFiles,
      );
      return task.wait();
    }

    core.backupApi.lacksSpaceForFiles = true;
    await expectLater(
      export(withFiles: true),
      throwsA(MockBackupErrors.filesDoNotFit),
    );
    expect(files, isNot(contains('/tmp/copy')));
    final part = await export(withFiles: false);
    core.backupApi.lacksSpaceForFiles = false;
    final all = await export(withFiles: true);
    expect((part.files, part.messageKeys), (0, 0));
    expect((all.files, all.messageKeys), (mockTransferReport.files, 0));
    final own = MockUsirApp(phone: MockPhone.regular(files: files));
    expect((await _open(own)).info().origin, BackupOrigin.own);
    final copy = await _open(own, path: '/tmp/copy');
    expect(copy.info().origin, BackupOrigin.unknown);
  });

  test('tasks can be held, driven and cancelled', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    core.backupApi.holdTasks = true;
    final task = await core.backup().exportBackup(
      path: _path,
      password: _password,
      withFiles: true,
    );
    final seen = task.progress().map((p) => p.done).toList();
    final held = core.backupApi.transfers.single;
    held.report(TaskProgress(done: BigInt.from(7), stage: 'messages'));
    expect(held.ended, isFalse);
    expect(core.phone.files, isEmpty);
    held.finish();
    await task.wait();
    expect(await seen, [BigInt.from(7)]);
    expect(core.phone.files, contains(_path));

    // Cancelled, it leaves no file.
    core.phone.files.clear();
    final cancelled = await core.backup().exportBackup(
      path: _path,
      password: _password,
      withFiles: true,
    );
    await cancelled.cancel();
    expect(core.backupApi.transfers.last.cancelRequested, isTrue);
    await expectLater(
      cancelled.wait(),
      _throwsUsir('USIR_CLIENT_CANCELLED', ErrorKind.cancelled),
    );
    expect(core.phone.files, isEmpty);
  });

  test('the new phone receives everything from the old one', () async {
    final core = MockUsirApp(
      phone: MockPhone.regular(
        phase: SessionPhase.takeoverPending,
        encryption: EncryptionState.notHeld,
      ),
    );
    final migration = await core.backup().receiveFromOldPhone();
    final states = <MigrationState>[];
    final ended = migration.states().forEach(states.add);
    final old = core.backupApi.migrations.single
      ..showNextQrCode()
      ..connect(digits: '042137');
    // Spaces do not count, and what cannot be the digits is no try.
    for (final typed in const ['', '04213', '0421377', 'abcdef']) {
      await expectLater(migration.enterNumbers(digits: typed), _throwsInvalid);
    }
    expect(await migration.enterNumbers(digits: '042138'), isFalse);
    expect(await migration.enterNumbers(digits: ' 042 137 '), isTrue);
    await expectLater(migration.enterNumbers(digits: '042137'), _throwsInvalid);
    old
      ..report(TaskProgress(done: BigInt.two, stage: 'messages'))
      ..finish();
    await ended;
    final [first, second, connecting, enter, _, moving, done] = states;
    String content(MigrationState state) =>
        (state as MigrationState_ShowQrCode).code.content;
    expect(content(first), isNot(content(second)));
    // The code holds a secret: printing the state does not show it.
    expect('$first', isNot(contains(content(first))));
    expect(connecting, const MigrationState.connecting());
    expect(enter, const MigrationState.enterNumbers());
    expect(moving, isA<MigrationState_Transferring>());
    expect(done, const MigrationState.done(report: mockTransferReport));
    expect(core.phone.security.value.encryption, EncryptionState.ready);
  });

  test('wrong digits or a dropped object move nothing', () async {
    final core = MockUsirApp(
      phone: MockPhone.regular(
        phase: SessionPhase.takeoverPending,
        encryption: EncryptionState.notHeld,
      ),
    );
    final refused = await core.backup().receiveFromOldPhone();
    core.backupApi.migrations.last.connect(digits: '042137');
    for (final typed in const ['042138', '000000', '731240']) {
      expect(await refused.enterNumbers(digits: typed), isFalse);
    }
    await expectLater(refused.enterNumbers(digits: '042137'), _throwsInvalid);
    expect(
      await refused.states().last,
      const MigrationState.failed(error: MockBackupErrors.migrationRefused),
    );
    final dropped = await core.backup().receiveFromOldPhone();
    final last = dropped.states().last;
    dropped.dispose();
    expect(
      await last,
      const MigrationState.failed(error: MockErrors.cancelled),
    );
    expect(core.phone.security.value.encryption, EncryptionState.notHeld);

    // Only a phone that is taking its account over receives one.
    final signedIn = MockUsirApp(phone: MockPhone.regular());
    await expectLater(signedIn.backup().receiveFromOldPhone(), _throwsInvalid);
  });

  test('the old phone sends to the phone whose code it scanned', () async {
    const link = 'usir://m#1/new-phone';
    final core = MockUsirApp(
      phone: MockPhone.regular(),
      links: {link: const LinkTarget.migration(deviceId: 'NEW')},
    );
    await expectLater(
      core.backup().sendToNewPhone(link: link),
      _throwsUsir('USIR_BACKUP_MIGRATION_OTHER_PHONE', ErrorKind.conflict),
    );
    expect(
      await core.openLink(link: link, entry: const LinkEntry.migrationScan()),
      const LinkTarget.migration(deviceId: 'NEW'),
    );
    final migration = await core.backup().sendToNewPhone(link: link);
    final states = migration.states().toList();
    core.backupApi.migrations.single.connect(digits: '042137');
    // The new phone asks for them, this one only shows them.
    await expectLater(migration.enterNumbers(digits: '042137'), _throwsInvalid);
    await migration.cancel();
    expect((await states).skip(1), const [
      MigrationState.connecting(),
      MigrationState.showNumbers(digits: '042137'),
      MigrationState.failed(error: MockErrors.cancelled),
    ]);

    // The phones can lose each other, and the user tries once more.
    final broken = await core.backup().sendToNewPhone(link: link);
    core.backupApi.migrations.last.finish(
      error: MockBackupErrors.migrationInterrupted,
    );
    expect(
      await broken.states().last,
      const MigrationState.failed(error: MockBackupErrors.migrationInterrupted),
    );
  });

  test('restores from the server with the recovery secret', () async {
    MockUsirApp core({
      RecoveryState recovery = RecoveryState.password,
      String? secret = _password,
      EncryptionState encryption = EncryptionState.notHeld,
    }) => MockUsirApp(
      phone: MockPhone.regular(
        encryption: encryption,
        recovery: recovery,
        recoverySecret: secret,
      ),
    );
    Future<void> fails(
      MockUsirApp core,
      String? secret,
      String code,
      ErrorKind kind,
    ) => expectLater(
      core.backup().restoreFromServer(secret: secret),
      _throwsUsir(code, kind),
    );

    final restored = core();
    await fails(
      restored,
      null,
      'USIR_SECURITY_CROSS_SIGNING_NOT_HELD',
      ErrorKind.conflict,
    );
    await fails(
      restored,
      'something else',
      'USIR_MATRIX_RECOVERY_SECRET_WRONG',
      ErrorKind.invalidInput,
    );
    final task = await restored.backup().restoreFromServer(secret: _password);
    final report = await task.wait();
    expect((report.conversations, report.messages), (0, 0));
    expect(report.messageKeys, greaterThan(0));
    expect(report.noMessageKeys, isFalse);
    expect(restored.phone.security.value.encryption, EncryptionState.ready);

    await fails(
      core(recovery: RecoveryState.missing, secret: null),
      _password,
      'USIR_MATRIX_RECOVERY_DISABLED',
      ErrorKind.conflict,
    );
    final withKey = core(
      recovery: RecoveryState.key,
      secret: '${MockSecurityApi.recoveryKeyStart} 0001',
    );
    await fails(
      withKey,
      'EsMo ckRe',
      'USIR_MATRIX_RECOVERY_KEY_MALFORMED',
      ErrorKind.invalidInput,
    );
    await fails(
      withKey,
      '${MockSecurityApi.recoveryKeyStart} 0002',
      'USIR_MATRIX_RECOVERY_SECRET_WRONG',
      ErrorKind.invalidInput,
    );
    withKey.backupApi.restoreError = MockBackupErrors.recoveryIncomplete;
    await fails(
      withKey,
      '${MockSecurityApi.recoveryKeyStart} 0001'.replaceAll(' ', ''),
      'USIR_MATRIX_RECOVERY_INCOMPLETE',
      ErrorKind.conflict,
    );

    // The old phone verified this one, or the account's key is here.
    for (final phone in [
      MockPhone.regular(recovery: RecoveryState.missing),
      MockPhone.keyIdentity(),
    ]) {
      final app = MockUsirApp(phone: phone);
      app.backupApi.noMessageKeys = true;
      final task = await app.backup().restoreFromServer();
      expect((await task.wait()).noMessageKeys, isTrue);
    }
  });

  test('exports the contacts', () async {
    const words = ContactsWords(
      title: '2026-07-01',
      contacts: '联系人',
      communities: '社群',
    );
    Future<ContactsReport> export(MockUsirApp core) =>
        core.backup().exportContacts(path: '/tmp/contacts.txt', words: words);
    final core = MockUsirApp(phone: MockPhone.regular());
    const report = ContactsReport(contacts: 5, communities: 2);
    expect(await export(core), report);
    expect(core.backupApi.contactsWords, words);
    core.phone.endSession(SessionReason.accountSuspended);
    expect(await export(core), report);
    await expectLater(export(MockUsirApp()), throwsA(MockErrors.noSession));
  });
}
