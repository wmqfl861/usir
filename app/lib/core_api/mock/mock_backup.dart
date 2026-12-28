// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import '../generated/api/app.dart';
import '../generated/api/backup.dart';
import '../generated/api/conversation.dart';
import '../generated/api/error.dart';
import '../generated/api/security.dart';
import '../generated/api/task.dart';
import '../session.dart';
import 'mock_conversation.dart';
import 'mock_security.dart';
import 'mock_support.dart';
import 'mock_task.dart';

/// The errors of backups, of moving to a new phone and of restoring from
/// the server that the mocks throw besides those of every module
/// ([MockErrors]) and [MockSecurityErrors]: the codes of
/// `core/usir-ffi/src/api/backup.rs`.
abstract final class MockBackupErrors {
  /// This is no backup file of this app.
  static const notABackup = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_BACKUP_NOT_A_BACKUP',
    message: 'not a backup file (mock core)',
  );

  /// The password is wrong.
  static const wrongPassword = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_BACKUP_WRONG_PASSWORD',
    message: 'the password is wrong (mock core)',
  );

  /// The file is not complete, was changed, or goes on as this app never
  /// writes it.
  static const damaged = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_BACKUP_DAMAGED',
    message: 'the file is damaged (mock core)',
  );

  /// The file does not begin as this app writes them.
  static const malformed = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_BACKUP_MALFORMED',
    message: 'the file does not begin as one of this app (mock core)',
  );

  /// A newer version of the app wrote the file.
  static const newerFormat = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_BACKUP_NEWER_FORMAT',
    message: 'a newer version of the app wrote the file (mock core)',
  );

  /// This phone does not have the memory that a password takes right now.
  static const noMemory = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_BACKUP_NO_MEMORY',
    message: 'there is not enough memory for the password (mock core)',
  );

  /// The file cannot be imported here, only read.
  static const notOwn = UsirError(
    kind: ErrorKind.forbidden,
    code: 'USIR_BACKUP_NOT_OWN',
    message: 'the file can only be read here (mock core)',
  );

  /// The file holds no key of a key identity.
  static const noKey = UsirError(
    kind: ErrorKind.notFound,
    code: 'USIR_BACKUP_NO_KEY',
    message: 'the file holds no key identity (mock core)',
  );

  /// The phone has no space for all pictures, voice messages and files of the
  /// backup, or of the old phone. Everything else is there. An export would
  /// fit without them.
  static const filesDoNotFit = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_BACKUP_FILES_DO_NOT_FIT',
    message: 'the phone has no space for all files (mock core)',
  );

  /// The QR code is not of the phone that is taking this account over.
  static const migrationOtherPhone = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_BACKUP_MIGRATION_OTHER_PHONE',
    message: 'this is not the new phone of the account (mock core)',
  );

  /// The two phones do not reach each other.
  static const migrationNotNearby = UsirError(
    kind: ErrorKind.network,
    code: 'USIR_BACKUP_MIGRATION_NOT_NEARBY',
    message: 'the phones do not reach each other (mock core)',
  );

  /// The other phone is not the account's old one, or the digits were wrong
  /// too often.
  static const migrationRefused = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_BACKUP_MIGRATION_REFUSED',
    message: 'the other phone was refused (mock core)',
  );

  /// The two phones lost each other on the way.
  static const migrationInterrupted = UsirError(
    kind: ErrorKind.network,
    code: 'USIR_BACKUP_MIGRATION_INTERRUPTED',
    message: 'the other phone is gone (mock core)',
  );

  /// The account has set up neither a recovery key nor a password.
  static const recoveryDisabled = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_MATRIX_RECOVERY_DISABLED',
    message: 'the account has set up no recovery (mock core)',
  );

  /// The server describes the copy of the keys as this app never does.
  static const recoveryParamsRejected = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_MATRIX_RECOVERY_PARAMS_REJECTED',
    message: 'the copy of the keys is not one of this app (mock core)',
  );

  /// The text is no recovery key, and the account has one.
  static const recoveryKeyMalformed = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_MATRIX_RECOVERY_KEY_MALFORMED',
    message: 'this is no recovery key (mock core)',
  );

  /// It is not the account's present recovery key or password.
  static const recoverySecretWrong = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_MATRIX_RECOVERY_SECRET_WRONG',
    message: 'the recovery key or password is wrong (mock core)',
  );

  /// The copy of the keys does not hold the encryption identity.
  static const recoveryIncomplete = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_MATRIX_RECOVERY_INCOMPLETE',
    message: 'the copy lacks the encryption identity (mock core)',
  );

  /// The copy holds another encryption identity than the server shows.
  static const crossSigningMismatch = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_MATRIX_CROSS_SIGNING_MISMATCH',
    message: 'the copy holds another encryption identity (mock core)',
  );
}

/// What came over in the mocks, unless a test says otherwise.
const mockTransferReport = TransferReport(
  conversations: 2,
  messages: 40,
  messageKeys: 3,
  files: 12,
  leftOut: 0,
  needsUpdate: false,
  unsent: 0,
  noMessageKeys: false,
);

/// [report] when the keys, or the pictures, voice messages and files, stay out
/// of it.
TransferReport _less(
  TransferReport report, {
  bool withKeys = true,
  required bool withFiles,
}) => TransferReport(
  conversations: report.conversations,
  messages: report.messages,
  messageKeys: withKeys ? report.messageKeys : 0,
  files: withFiles ? report.files : 0,
  leftOut: report.leftOut,
  needsUpdate: report.needsUpdate,
  unsent: report.unsent,
  noMessageKeys: report.noMessageKeys,
);

/// A backup file or key file as the mocks know it, by its path in
/// [MockPhone.files].
class MockBackup {
  const MockBackup({
    required this.userId,
    required this.password,
    this.key,
    this.keyFile = false,
    this.encryptionIdentity = 1,
    this.createdAtMs = 1797465600000,
    this.damaged = false,
    this.openError,
    this.report = mockTransferReport,
    this.conversations = const [
      ArchivedConversation(
        conversationId: 'mock-archived-chat',
        kind: ArchivedKind.chat,
        name: 'Alice',
        lastActivityAtMs: 1797465000000,
      ),
      ArchivedConversation(
        conversationId: 'mock-archived-channel',
        kind: ArchivedKind.channel,
        name: 'general',
        communityName: '读书会',
        lastActivityAtMs: 1797460000000,
      ),
    ],
  });

  /// The account it is of.
  final String userId;

  /// What opens it.
  final String password;

  /// The key of a key identity in it ([MockMnemonics]).
  final int? key;

  /// Whether it is a key file, which holds nothing but [key].
  final bool keyFile;

  /// Which encryption identity of a regular account it holds
  /// ([MockPhone.encryptionIdentity]); `null` for none.
  final int? encryptionIdentity;

  /// When it was exported.
  final int createdAtMs;

  /// Part of it is unreadable: importing ends with
  /// [MockBackupErrors.damaged], unless the user accepts that.
  final bool damaged;

  /// What opening it fails with, for example [MockBackupErrors.newerFormat].
  final UsirError? openError;

  /// What importing it gives. What is left out then is missing when it is
  /// opened to be read as well.
  final TransferReport report;

  /// What is in it.
  final List<ArchivedConversation> conversations;
}

/// A task of the mock core with a result. It runs through by itself unless
/// the test holds it ([MockBackupApi.holdTasks]): then the test drives it
/// with [report] and [finish].
class _MockResultTask<T> with MockOpaque {
  _MockResultTask(this._result, {required bool held, required String stage}) {
    if (held) return;
    scheduleMicrotask(() {
      report(TaskProgress(done: BigInt.one, total: BigInt.two, stage: stage));
      report(TaskProgress(done: BigInt.two, total: BigInt.two, stage: stage));
      finish();
    });
  }

  final T Function() _result;
  final _task = MockTaskHandle();
  late final T _given;

  /// Whether the app asked the task to stop.
  bool get cancelRequested => _task.cancelRequested;

  /// Whether the task has ended.
  bool get ended => _task.ended;

  /// Sends a progress update to the listeners.
  void report(TaskProgress progress) => _task.report(progress);

  /// Ends the task: with its result, or with [error].
  void finish([UsirError? error]) {
    if (ended) return;
    if (error == null) {
      try {
        _given = _result();
      } on UsirError catch (refused) {
        return _task.finish(refused);
      }
    }
    _task.finish(error);
  }

  Stream<TaskProgress> progress() => _task.progress();

  Future<void> cancel() => _task.cancel();

  Future<T> wait() async {
    await _task.wait();
    return _given;
  }
}

/// The mock of [TransferTask].
class MockTransferTask extends _MockResultTask<TransferReport>
    implements TransferTask {
  MockTransferTask._(super._result, {required super.held})
    : super(stage: 'messages');
}

/// The mock of [ReadOnlyTask].
class MockReadOnlyTask extends _MockResultTask<ReadOnlyArchive>
    implements ReadOnlyTask {
  MockReadOnlyTask._(super._result, {required super.held})
    : super(stage: 'messages');

  bool _handedOut = false;

  @override
  Future<ReadOnlyArchive> wait() async {
    final archive = await super.wait();
    if (_handedOut) throw MockErrors.notFound;
    _handedOut = true;
    return archive;
  }
}

/// The mock of [BackupFile]: [file], opened with its password.
class MockBackupFile with MockOpaque implements BackupFile {
  MockBackupFile._(this._api, this.file);

  final MockBackupApi _api;

  /// The file.
  final MockBackup file;

  /// The login that knows whose keys are in it.
  Object? _checkedBy;

  @override
  BackupInfo info() {
    final phone = _api.phone;
    final session = phone.session.value;
    final isOfAccount = session.isLoggedIn && session.userId == file.userId;
    return BackupInfo(
      userId: file.userId,
      createdAtMs: file.createdAtMs,
      keyFile: file.keyFile,
      origin: isOfAccount && _checkedBy != phone.login
          ? BackupOrigin.notChecked
          : phone.originOf(file),
      canLogIn: file.key != null && phone.canSignIn(file.userId),
    );
  }

  @override
  Future<void> checkOrigin() async => _checkedBy = _api.phone.checkOrigin();

  @override
  Future<void> logIn() async {
    final key = file.key;
    if (key == null) throw MockBackupErrors.noKey;
    _api.phone.signInWithBackup(key, MockPhone.serverOf(file.userId));
    _checkedBy = _api.phone.login;
  }

  @override
  Future<TransferTask> importIntoAccount({required bool acceptDamaged}) async {
    if (info().origin case BackupOrigin.unknown || BackupOrigin.notChecked) {
      throw MockBackupErrors.notOwn;
    }
    return _api._transfer(() {
      if (file.damaged && !acceptDamaged) throw MockBackupErrors.damaged;
      if (info().origin == BackupOrigin.own) {
        _api.phone.updateSecurity(encryption: EncryptionState.ready);
      }
      if (_api.lacksSpaceForFiles && file.report.files > 0) {
        throw MockBackupErrors.filesDoNotFit;
      }
      return file.report;
    });
  }

  @override
  Future<ReadOnlyTask> openReadOnly() async {
    final task = MockReadOnlyTask._(
      () => MockReadOnlyArchive._(_api, info(), file),
      held: _api.holdTasks,
    );
    _api.readings.add(task);
    return task;
  }
}

/// The mock of [ReadOnlyArchive]: the conversations of [file].
class MockReadOnlyArchive with MockOpaque implements ReadOnlyArchive {
  MockReadOnlyArchive._(this._api, this._info, this.file);

  final MockBackupApi _api;
  final BackupInfo _info;

  /// The file.
  final MockBackup file;

  /// The conversations opened so far, by ID. Those that the test puts there
  /// before are in it, such as one with pictures.
  final Map<String, MockConversation> opened = {};

  /// Every conversation: the user can only read it, and has read everything.
  static const _readable = ConversationState(
    noSend: NoSendReason.archive(),
    unread: 0,
    unreadMentions: 0,
    mute: MuteState(muted: false),
    mayMentionEveryone: false,
    otherAccounts: [],
  );

  @override
  BackupInfo info() => _info;

  @override
  MissingParts missing() => MissingParts(
    damaged: file.damaged,
    leftOut: file.report.leftOut,
    needsUpdate: file.report.needsUpdate,
  );

  @override
  Future<List<ArchivedConversation>> conversations() async =>
      file.keyFile ? const [] : file.conversations;

  @override
  Future<Conversation> openConversation({
    required String conversationId,
  }) async {
    final known = (await conversations()).any(
      (conversation) => conversation.conversationId == conversationId,
    );
    if (!known) throw MockErrors.notFound;
    return opened.putIfAbsent(
      conversationId,
      () => MockConversation(
        conversationId,
        state: _readable,
        start: const HistoryStart.archive(),
      ),
    );
  }

  @override
  Future<TransferTask> exportAgain({
    required String path,
    required String password,
    required bool withFiles,
  }) async {
    MockPhone.requireStrong(password);
    final report = _less(file.report, withKeys: false, withFiles: withFiles);
    return _api._transfer(() {
      if (report.files > 0 && _api.lacksSpaceForFiles) {
        throw MockBackupErrors.filesDoNotFit;
      }
      // It holds no keys, so nobody can import it.
      _api.phone.files[path] = MockBackup(
        userId: file.userId,
        password: password,
        encryptionIdentity: null,
        createdAtMs: file.createdAtMs,
        report: report,
        conversations: file.conversations,
      );
      return report;
    });
  }
}

/// The mock of [Migration]. The test plays the other phone with [connect],
/// [report] and [finish].
class MockMigration with MockOpaque implements Migration {
  MockMigration._({
    required this.isNewPhone,
    required MigrationState first,
    required this._onDone,
  }) : _states = MockProgression(
         first,
         isLast: (state) =>
             state is MigrationState_Done || state is MigrationState_Failed,
       );

  /// How often the user can type the digits.
  static const tries = 3;

  /// Whether this phone is the new one, which shows the QR code and asks for
  /// the digits that the old one shows.
  final bool isNewPhone;

  final MockProgression<MigrationState> _states;
  final void Function() _onDone;
  int _codes = 1;
  String? _digits;
  int _wrong = 0;

  /// Where it stands.
  MigrationState get state => _states.value;

  static MigrationState _qrCode(int number) => MigrationState.showQrCode(
    code: MigrationQrCode(
      content: 'usir://m#1/mock-migration-code-$number',
      deviceId: 'MOCKNEWPHONEAAAA',
      expiresAtMs: 1797465600000 + number * 120000,
    ),
  );

  /// The new phone shows another QR code: the one before expired, or an
  /// attempt with it failed.
  void showNextQrCode() {
    if (isNewPhone) _states.value = _qrCode(++_codes);
  }

  /// The two phones find each other. With a regular account the old one then
  /// shows [digits], and the new one asks for them.
  void connect({String? digits}) {
    _states.value = const MigrationState.connecting();
    if (digits == null) return;
    _digits = digits;
    _states.value = isNewPhone
        ? const MigrationState.enterNumbers()
        : MigrationState.showNumbers(digits: digits);
  }

  /// How far the data is on its way.
  void report(TaskProgress progress) =>
      _states.value = MigrationState.transferring(progress: progress);

  /// It ends: with everything moved, or with [error].
  void finish({UsirError? error, TransferReport report = mockTransferReport}) {
    if (_states.ended) return;
    if (error == null) _onDone();
    _states.value = error == null
        ? MigrationState.done(report: report)
        : MigrationState.failed(error: error);
  }

  @override
  Stream<MigrationState> states() => _states.stream();

  @override
  Future<bool> enterNumbers({required String digits}) async {
    final typed = digits.replaceAll(RegExp(r'\D'), '');
    if (state is! MigrationState_EnterNumbers || typed.length != 6) {
      throw MockErrors.invalidInput;
    }
    if (typed == _digits) {
      report(TaskProgress(done: BigInt.zero, stage: 'keys'));
      return true;
    }
    if (++_wrong == tries) finish(error: MockBackupErrors.migrationRefused);
    return false;
  }

  @override
  Future<void> cancel() async => finish(error: MockErrors.cancelled);

  @override
  void dispose() {
    finish(error: MockErrors.cancelled);
    super.dispose();
  }
}

/// The mock of [BackupApi], on fake data in memory. WP4 adds a fake here
/// for every function it gives the Rust object.
///
/// The files are those of [phone] ([MockPhone.files]): tests put them there,
/// and exporting writes them. Tasks run through by themselves, unless
/// [holdTasks] is set: the tests then end the ones in [transfers] and
/// [readings]. In [migrations] the test plays the other phone.
class MockBackupApi with MockOpaque implements BackupApi {
  /// The phone; [MockUsirApp] puts its own here.
  MockPhone phone = MockPhone();

  /// The tasks started from now on wait for the test.
  bool holdTasks = false;

  /// The exports, imports and restores started so far, the latest last.
  final List<MockTransferTask> transfers = [];

  /// The files opened to be read so far, the latest last.
  final List<MockReadOnlyTask> readings = [];

  /// The moves from phone to phone started so far, the latest last.
  final List<MockMigration> migrations = [];

  /// Takes each of them as it begins, for a test with two phones.
  void Function(MockMigration migration)? onMigration;

  /// The QR codes of the phone that is taking the account over;
  /// [MockUsirApp.openLink] adds those that it takes with
  /// [LinkEntry.migrationScan].
  final Set<String> migrationLinks = {};

  /// Whether the phone has no space for the pictures and files: an export
  /// with them, also of an archive, ends with
  /// [MockBackupErrors.filesDoNotFit], and an import once everything else is
  /// here.
  bool lacksSpaceForFiles = false;

  /// Whether the server has no backup of the message keys that this phone
  /// can open.
  bool noMessageKeys = false;

  /// What [restoreFromServer] fails with, for example
  /// [MockBackupErrors.recoveryIncomplete].
  UsirError? restoreError;

  /// What [exportContacts] writes.
  ContactsReport contacts = const ContactsReport(contacts: 5, communities: 2);

  /// What the app gave it to write around them, the last time.
  ContactsWords? contactsWords;

  MockTransferTask _transfer(TransferReport Function() result) {
    final task = MockTransferTask._(result, held: holdTasks);
    transfers.add(task);
    return task;
  }

  @override
  Future<TransferTask> exportBackup({
    required String path,
    required String password,
    required bool withFiles,
  }) async {
    MockPhone.requireStrong(password);
    final report = _less(mockTransferReport, withFiles: withFiles);
    final backup = _backup(password, report);
    return _transfer(() {
      if (withFiles && lacksSpaceForFiles) {
        throw MockBackupErrors.filesDoNotFit;
      }
      phone.files[path] = backup;
      return report;
    });
  }

  @override
  Future<bool> backupHasKeys() async {
    final backup = _backup('');
    return phone.security.value.keyIdentity
        ? backup.key != null
        : backup.encryptionIdentity != null;
  }

  /// A backup of the account as it is now, which gives [report].
  MockBackup _backup(
    String password, [
    TransferReport report = mockTransferReport,
  ]) {
    final session = phone.session.value;
    final userId = session.userId;
    if (userId == null) throw MockErrors.noSession;
    final SecurityState(:keyReplacement, :encryption, :alerts) =
        phone.security.value;
    if (keyReplacement == KeyReplacement.underWay) {
      throw MockSecurityErrors.keyRotationUnderWay;
    }
    return MockBackup(
      userId: userId,
      password: password,
      report: report,
      key: alerts.contains(SecurityAlert.keyUnreadable) ? null : phone.key,
      // These go with the login.
      encryptionIdentity:
          session.isLoggedIn && encryption == EncryptionState.ready
          ? phone.encryptionIdentity
          : null,
    );
  }

  @override
  Future<BackupFile> openBackup({
    required String path,
    required String password,
  }) async {
    final file = MockBackupFile._(this, phone.openFile(path, password));
    try {
      await file.checkOrigin();
    } on UsirError {
      // It opens all the same.
    }
    return file;
  }

  MockMigration _migration({
    required bool isNewPhone,
    required MigrationState first,
  }) {
    final migration = MockMigration._(
      isNewPhone: isNewPhone,
      first: first,
      onDone: () {
        if (isNewPhone) {
          phone.updateSecurity(encryption: EncryptionState.ready);
        }
      },
    );
    migrations.add(migration);
    onMigration?.call(migration);
    return migration;
  }

  @override
  Future<Migration> receiveFromOldPhone() async {
    if (phone.session.value.phase != SessionPhase.takeoverPending) {
      throw MockErrors.invalidInput;
    }
    phone.throwServerError();
    return _migration(isNewPhone: true, first: MockMigration._qrCode(1));
  }

  @override
  Future<Migration> sendToNewPhone({required String link}) async {
    phone.throwServerError();
    if (!migrationLinks.contains(link)) {
      throw MockBackupErrors.migrationOtherPhone;
    }
    return _migration(
      isNewPhone: false,
      first: const MigrationState.connecting(),
    );
  }

  @override
  Future<TransferTask> restoreFromServer({String? secret}) async {
    phone.throwServerError();
    _checkRecovery(secret);
    final error = restoreError;
    if (error != null) throw error;
    return _transfer(() {
      phone.updateSecurity(encryption: EncryptionState.ready);
      return TransferReport(
        // The messages come as the app opens the conversations.
        conversations: 0,
        messages: 0,
        messageKeys: noMessageKeys ? 0 : mockTransferReport.messageKeys,
        files: 0,
        leftOut: 0,
        needsUpdate: false,
        unsent: 0,
        noMessageKeys: noMessageKeys,
      );
    });
  }

  void _checkRecovery(String? secret) {
    if (phone.key != null) return;
    final security = phone.security.value;
    if (secret == null) {
      if (security.encryption == EncryptionState.ready) return;
      throw MockSecurityErrors.crossSigningNotHeld;
    }
    final expected = phone.recoverySecret;
    if (security.recovery == RecoveryState.missing || expected == null) {
      throw MockBackupErrors.recoveryDisabled;
    }
    // Spaces in a recovery key do not count, and its length shows whether
    // the text can be one.
    String plain(String text) => security.recovery == RecoveryState.key
        ? text.replaceAll(RegExp(r'\s'), '')
        : text.trim();
    if (plain(secret) == plain(expected)) {
      return phone.knownSecrets.addAll(phone.account?.knownSecrets ?? const {});
    }
    phone.knownSecrets.putIfAbsent(MockPhone.plainSecret(secret), () => 0);
    throw security.recovery == RecoveryState.key &&
            plain(secret).length != plain(expected).length
        ? MockBackupErrors.recoveryKeyMalformed
        : MockBackupErrors.recoverySecretWrong;
  }

  @override
  Future<ContactsReport> exportContacts({
    required String path,
    required ContactsWords words,
  }) async {
    if (phone.session.value.userId == null) throw MockErrors.noSession;
    contactsWords = words;
    return contacts;
  }
}
