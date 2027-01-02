// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:typed_data';

import 'package:clock/clock.dart';

import '../../generated/usir_constants.g.dart';
import '../../generated/usir_error_codes.g.dart';
import '../generated/api/app.dart';
import '../generated/api/auth.dart';
import '../generated/api/backup.dart';
import '../generated/api/error.dart';
import '../generated/api/reports.dart';
import '../generated/api/security.dart';
import '../generated/api/settings.dart';
import '../generated/api/task.dart';
import '../session.dart';
import 'mock_auth.dart';
import 'mock_backup.dart';
import 'mock_server.dart';
import 'mock_settings.dart';
import 'mock_support.dart';
import 'mock_task.dart';

/// The errors of key identities and of the account's security that the
/// mocks throw besides those of every module ([MockErrors]): the codes of
/// `core/usir-ffi/src/api/security.rs`.
abstract final class MockSecurityErrors {
  /// The function is for key identities, and this phone holds none.
  static const noKeyIdentity = UsirError(
    kind: ErrorKind.notFound,
    code: 'USIR_SECURITY_NO_KEY_IDENTITY',
    message: 'this phone holds no key identity (mock core)',
  );

  /// A new key already waits on this phone.
  static const keyIdentityExists = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_SECURITY_KEY_IDENTITY_EXISTS',
    message: 'a new key waits on this phone already (mock core)',
  );

  /// The key belongs to the account that is logged in.
  static const keyIdentityInUse = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_SECURITY_KEY_IDENTITY_IN_USE',
    message: 'the account that is logged in uses the key (mock core)',
  );

  /// The key in this phone's secure storage cannot be read.
  static const keyIdentityUnreadable = UsirError(
    kind: ErrorKind.internal,
    code: 'USIR_SECURITY_KEY_IDENTITY_UNREADABLE',
    message: 'the stored key cannot be read (mock core)',
  );

  /// A newer version of the app wrote the key.
  static const keyIdentityNewer = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_SECURITY_KEY_IDENTITY_NEWER',
    message: 'a newer version of the app wrote the key (mock core)',
  );

  /// The text is not 12 words.
  static const mnemonicWordCount = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_SECURITY_MNEMONIC_WORD_COUNT',
    message: 'not 12 words (mock core)',
  );

  /// A word of the text is not in the list of the others.
  static const mnemonicUnknownWord = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_SECURITY_MNEMONIC_UNKNOWN_WORD',
    message: 'a word is not in the list (mock core)',
  );

  /// The words do not belong together.
  static const mnemonicChecksum = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_SECURITY_MNEMONIC_CHECKSUM',
    message: 'the words do not belong together (mock core)',
  );

  /// Neither backup of the new key has been checked yet.
  static const backupUnchecked = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_SECURITY_BACKUP_UNCHECKED',
    message: 'no backup of the new key was checked (mock core)',
  );

  /// The password is too short or too simple.
  static const passwordWeak = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_SECURITY_PASSWORD_WEAK',
    message: 'the password is too short or too simple (mock core)',
  );

  /// The recovery key or password may open an encryption identity that the
  /// account had before.
  static const recoverySecretReused = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_SECURITY_RECOVERY_SECRET_REUSED',
    message: 'the user has had this recovery key or password (mock core)',
  );

  /// This phone does not hold the account's encryption identity.
  static const crossSigningNotHeld = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_SECURITY_CROSS_SIGNING_NOT_HELD',
    message: 'this phone does not hold the encryption identity (mock core)',
  );

  /// The contact's identity is no longer what the user was shown.
  static const checkChanged = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_SECURITY_CHECK_CHANGED',
    message: "the contact's identity changed once more (mock core)",
  );

  /// There is nothing the user could confirm.
  static const notConfirmable = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_SECURITY_NOT_CONFIRMABLE',
    message: 'there is nothing to confirm (mock core)',
  );

  /// The QR code on the contact's phone and what the servers show do not
  /// fit together.
  static const inPersonMismatch = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_SECURITY_IN_PERSON_MISMATCH',
    message: 'the QR code does not fit what the servers show (mock core)',
  );

  /// The user scans the code of a contact whose identity this version of the
  /// app does not know how to check ([WarningReason.updateNeeded]).
  static const inPersonNewerVersion = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_LINK_NEWER_VERSION',
    message: 'the identity is in a newer format (mock core)',
  );

  /// Not while the key is being replaced.
  static const keyRotationUnderWay = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_MATRIX_KEY_ROTATION_UNDER_WAY',
    message: 'the key is being replaced (mock core)',
  );

  /// This phone's clock is too far away from the server's.
  static const clockWrong = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_SECURITY_CLOCK_WRONG',
    message: "this phone's clock is wrong (mock core)",
  );

  /// Somebody else has replaced the key of the account before.
  static const keyRotationConflict = UsirError(
    kind: ErrorKind.conflict,
    code: UsirErrorCodes.authKeyRotationConflict,
    message: 'somebody else has replaced the key (mock core)',
  );

  /// The key was replaced as often as it can be.
  static const keyChainFull = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.authKeyChainFull,
    message: 'the key was replaced too often (mock core)',
  );
}

/// The 12 words as the mocks know them, from a small part of the two word
/// lists. A key is a number, and its words are the 12 from that place of
/// the list on, going round at the end, in one language as in the other.
/// 12 words of a list that are nobody's words this way have a wrong
/// checksum.
abstract final class MockMnemonics {
  /// Some words of the English list, in its order.
  static const english = [
    'able', 'about', 'above', 'blossom', 'camera', 'candy', //
    'desert', 'early', 'engine', 'forest', 'garden', 'hockey',
    'island', 'jungle', 'kitchen', 'ladder', 'market', 'narrow',
    'ocean', 'paper', 'quality', 'river', 'silver', 'table',
  ];

  /// Some words of the Chinese list.
  static const chineseSimplified = [
    '山', '水', '火', '土', '木', '金', '日', '月', '星', '云', '风', '雨', //
    '田', '谷', '米', '竹', '石', '河', '海', '花', '草', '鱼', '鸟', '马',
  ];

  /// How many keys there are: the first is 0.
  static const keys = 24;

  /// How many words a key has.
  static const length = 12;

  /// The most words that [complete] gives.
  static const maxCompletions = 8;

  static List<String> _list(MnemonicLanguage language) => switch (language) {
    MnemonicLanguage.english => english,
    MnemonicLanguage.chineseSimplified => chineseSimplified,
  };

  /// The words of [key], in order.
  static List<String> words(
    int key, {
    MnemonicLanguage language = MnemonicLanguage.english,
  }) {
    final list = _list(language);
    return [for (var i = 0; i < length; i++) list[(key + i) % list.length]];
  }

  /// The words of [key] as one text.
  static String text(
    int key, {
    MnemonicLanguage language = MnemonicLanguage.english,
  }) => words(key, language: language).join(' ');

  static final _ascii = RegExp(r'^[\x00-\x7f]+$');

  /// The words in [text]: Chinese ones need no space between them.
  static List<String> read(String text) => [
    for (final part in text.split(RegExp(r'\s+')))
      if (part.isNotEmpty)
        if (_ascii.hasMatch(part))
          part.toLowerCase()
        else
          for (final rune in part.runes) String.fromCharCode(rune),
  ];

  /// What [text] amounts to, as `AuthApi.checkMnemonic` answers.
  static MnemonicCheck check(String text) {
    final read = MockMnemonics.read(text);
    // The list of most of the words; that of the first word when there is
    // no telling.
    final inEnglish = read.where(english.contains).length;
    final inChinese = read.where(chineseSimplified.contains).length;
    final isEnglish = inEnglish == inChinese
        ? read.isEmpty || _ascii.hasMatch(read.first)
        : inEnglish > inChinese;
    final list = isEnglish ? english : chineseSimplified;
    final MnemonicProblem? problem;
    if (read.length != length) {
      problem = MnemonicProblem.wordCount;
    } else if (!read.every(list.contains)) {
      problem = MnemonicProblem.unknownWord;
    } else if (_keyOf(read, list) == null) {
      problem = MnemonicProblem.checksum;
    } else {
      problem = null;
    }
    return MnemonicCheck(
      words: [
        for (final word in read)
          MnemonicWord(text: word, known: list.contains(word)),
      ],
      problem: problem,
    );
  }

  static int? _keyOf(List<String> read, List<String> list) {
    final first = list.indexOf(read.first);
    for (var i = 0; i < length; i++) {
      if (read[i] != list[(first + i) % list.length]) return null;
    }
    return first;
  }

  /// The key whose words are [text]; throws what the core library does when
  /// they are nobody's.
  static int keyOf(String text) {
    final problem = check(text).problem;
    if (problem != null) {
      throw switch (problem) {
        MnemonicProblem.wordCount => MockSecurityErrors.mnemonicWordCount,
        MnemonicProblem.unknownWord => MockSecurityErrors.mnemonicUnknownWord,
        MnemonicProblem.checksum => MockSecurityErrors.mnemonicChecksum,
      };
    }
    final first = read(text).first;
    final place = english.indexOf(first);
    return place >= 0 ? place : chineseSimplified.indexOf(first);
  }

  /// The words that begin with [prefix], as `AuthApi.completeMnemonicWord`
  /// answers.
  static List<String> complete(String prefix) {
    final typed = prefix.trim().toLowerCase();
    if (typed.isEmpty) return const [];
    return [
      for (final word in english.followedBy(chineseSimplified))
        if (word.startsWith(typed)) word,
    ].take(maxCompletions).toList();
  }
}

/// A state that the mock core streams until it ends: the current one first,
/// then every change; after the last one the stream closes.
class MockProgression<T> {
  MockProgression(this._value, {required this._isLast});

  T _value;
  final bool Function(T value) _isLast;
  final _changes = StreamController<T>.broadcast(sync: true);

  /// The current state.
  T get value => _value;

  /// Whether the last state was reached.
  bool get ended => _isLast(_value);

  /// Goes on to another state. Does nothing after the last one.
  set value(T value) {
    if (ended) return;
    _value = value;
    _changes.add(value);
    if (ended) _changes.close();
  }

  /// A new stream: the current state, then the changes.
  Stream<T> stream() => Stream<T>.multi((listener) {
    listener.add(_value);
    if (ended) {
      listener.close();
      return;
    }
    final changes = _changes.stream.listen(
      listener.add,
      onDone: listener.close,
    );
    listener.onCancel = changes.cancel;
  });
}

/// The phone that the mocks of signing in, of the settings, of the account's
/// security and of its backups share: who is logged in on it, how safe the
/// account is, the settings and files on it, and the servers it reaches.
/// [MockUsirApp] gives its mocks the same one.
///
/// The keys of key identities are the numbers of [MockMnemonics]. Tests
/// begin with [MockPhone.new] for a phone without an account,
/// [MockPhone.regular] or [MockPhone.keyIdentity], and change what the app
/// sees with [session], [updateSecurity] and the other fields.
class MockPhone {
  MockPhone({
    SessionState session = const SessionState(phase: SessionPhase.signedOut),
    SecurityState? security,
    this.key,
    this.recoverySecret,
    LoginIdentity? loginIdentity,
    OwnProfile? profile,
    Settings settings = MockSettingsApi.defaults,
    List<MockServer>? servers,
    Map<String, List<int>>? serverKeys,
    Map<String, MockBackup>? files,
  }) : session = MockValue(session),
       security = MockValue(security ?? _securityOf(session, key)),
       profile = MockValue(profile ?? _profileOf(session)),
       settings = MockValue(settings),
       servers = {
         for (final server
             in servers ?? [MockServer(), MockServer(name: 'usir.test')])
           server.name: server,
       },
       serverKeys = serverKeys ?? {},
       files = files ?? {} {
    final (userId, key) = (session.userId, this.key);
    if (userId == null) return;
    profiles[userId] = this.profile.value!;
    final name = serverOf(userId);
    final server = this.servers.putIfAbsent(name, () => MockServer(name: name));
    if (key != null) {
      this.loginIdentity = const LoginIdentity.key();
      this.serverKeys.putIfAbsent(userId, () => [key]);
    } else {
      final identity = this.loginIdentity = loginIdentity ?? defaultIdentity;
      server.accounts.putIfAbsent(identity, () => MockAccount(userId));
    }
  }

  /// A phone with a regular account logged in. It holds the encryption
  /// identity, and by default nothing would bring that back.
  MockPhone.regular({
    String userId = '@umockaccountaaaa:usir.test',
    SessionPhase phase = SessionPhase.signedIn,
    EncryptionState encryption = EncryptionState.ready,
    RecoveryState recovery = RecoveryState.missing,
    String? recoverySecret,
    LoginIdentity? loginIdentity,
    List<MockServer>? servers,
    Map<String, MockBackup>? files,
  }) : this(
         session: SessionState(phase: phase, userId: userId),
         security: SecurityState(
           keyIdentity: false,
           encryption: encryption,
           recovery: recovery,
           keyReplacement: KeyReplacement.none,
           alerts: const [],
         ),
         recoverySecret: recoverySecret,
         loginIdentity: loginIdentity,
         servers: servers,
         files: files,
       );

  /// A phone with a key identity logged in, whose only key is [key].
  MockPhone.keyIdentity({
    int key = 0,
    String server = 'usir.test',
    SessionPhase phase = SessionPhase.signedIn,
    Map<String, MockBackup>? files,
  }) : this(
         session: SessionState(phase: phase, userId: accountOf(key, server)),
         key: key,
         files: files,
       );

  /// How a regular account logs in, unless a test says otherwise.
  static const defaultIdentity = LoginIdentity.email(address: 'me@example.org');

  /// The account of the key identity that begins with [key] on [server].
  static String accountOf(int key, String server) =>
      '@k${'mockkeyidentity'.padRight(31, '2')}'
      '${String.fromCharCode(0x61 + key)}:$server';

  static SecurityState _securityOf(SessionState session, int? key) {
    final signedIn = session.userId != null;
    return SecurityState(
      keyIdentity: key != null,
      encryption: signedIn ? EncryptionState.ready : EncryptionState.unknown,
      recovery: !signedIn
          ? RecoveryState.unknown
          : key != null
          ? RecoveryState.identityBackup
          : RecoveryState.missing,
      keyReplacement: KeyReplacement.none,
      alerts: const [],
    );
  }

  static OwnProfile? _profileOf(SessionState session) => switch (session) {
    SessionState(:final userId?) => OwnProfile(userId: userId),
    _ => null,
  };

  /// Who is logged in: what [MockUsirApp.sessionState] streams.
  final MockValue<SessionState> session;

  /// What [MockSecurityApi.securityState] streams.
  final MockValue<SecurityState> security;

  /// What [MockSettingsApi.ownProfile] streams.
  final MockValue<OwnProfile?> profile;

  /// The profiles that the servers have, by account.
  final Map<String, OwnProfile> profiles = {};

  /// What [MockSettingsApi.settings] streams.
  final MockValue<Settings> settings;

  /// The servers that this phone reaches, by name. All others are offline.
  final Map<String, MockServer> servers;

  /// How the account on this phone logs in.
  LoginIdentity? loginIdentity;

  /// The login at Google or Apple that the user is at right now, whose
  /// answer [MockUsirApp.openLink] takes.
  MockServiceCheck? serviceCheck;

  /// Stands for the login on this phone: another one after every [signIn].
  Object login = Object();

  /// The key of the key identity that is logged in; `null` for a regular
  /// account.
  int? key;

  /// The key of the key identity whose archive cannot be opened
  /// ([SessionPhase.archiveUnavailable]): the key is not in there, and
  /// still on this phone.
  int? keyWithoutArchive;

  /// What [MockAuthApi.archiveState] streams.
  final archive = MockValue(const ArchiveState(damaged: false));

  /// Brings back the account whose archive is damaged and cannot be opened.
  void Function()? _bringBack;

  /// The recovery key or password of the regular account that is logged in.
  String? recoverySecret;

  /// The recovery keys and passwords that this phone knows again, without
  /// their spaces, and which encryption identity they recovered: 0 when the
  /// user has only typed them, and they did not work.
  final Map<String, int> knownSecrets = {};

  /// A recovery key or password without the spaces the user may have typed.
  static String plainSecret(String secret) =>
      secret.replaceAll(RegExp(r'\s'), '');

  /// Which encryption identity the account has: another number once it was
  /// reset. The files of an earlier one are nobody's.
  int encryptionIdentity = 1;

  /// The keys of the key identities on the servers, by account: the present
  /// one last.
  final Map<String, List<int>> serverKeys;

  /// The accounts that were deleted, or that the operator closed.
  final Set<String> deactivated = {};

  /// The accounts that are logged in on another phone, too: logging in to
  /// one ends in [SessionPhase.takeoverPending].
  final Set<String> inUseElsewhere = {};

  /// Whether the messages of the account were on this phone before the
  /// login that is under way, so that giving it up keeps them.
  bool _hadMessages = false;

  /// The key identity that waits on this phone while no account is here:
  /// one that is to be registered, or one that an account has whose login
  /// was not completed.
  MockNewKey? waitingKey;

  /// The backup files and key files on this phone, by path.
  final Map<String, MockBackup> files;

  /// Whether the core library stays at [EncryptionState.settingUp] after a
  /// key identity logged in, until the test calls [updateSecurity].
  bool holdSetUp = false;

  /// What every function that asks a server fails with, for example
  /// [MockErrors.offline]; `null` lets them through.
  UsirError? serverError;

  /// Changes some of [security] and tells every listener. As long as the key
  /// is being replaced the phone sets its encryption up, which it has then.
  void updateSecurity({
    EncryptionState? encryption,
    RecoveryState? recovery,
    KeyReplacement? keyReplacement,
    List<SecurityAlert>? alerts,
  }) {
    final now = security.value;
    final replacement = keyReplacement ?? now.keyReplacement;
    final wasUnderWay = now.keyReplacement == KeyReplacement.underWay;
    security.value = SecurityState(
      keyIdentity: now.keyIdentity,
      encryption: replacement == KeyReplacement.underWay
          ? EncryptionState.settingUp
          : encryption ??
                (wasUnderWay ? EncryptionState.ready : now.encryption),
      recovery: recovery ?? now.recovery,
      keyReplacement: replacement,
      alerts: alerts ?? now.alerts,
    );
  }

  /// Takes [alerts] out of what the app warns about.
  void settle(Set<SecurityAlert> alerts) => updateSecurity(
    alerts: [
      for (final alert in security.value.alerts)
        if (!alerts.contains(alert)) alert,
    ],
  );

  /// Whether [userId] can log in here: this phone has no account, or only
  /// what is left of that one.
  bool canSignIn(String userId) => switch (session.value.phase) {
    SessionPhase.signedOut => true,
    SessionPhase.archiveUnavailable =>
      session.value.reason != SessionReason.archiveTooNew,
    SessionPhase.readOnly => session.value.userId == userId,
    SessionPhase.signedIn || SessionPhase.takeoverPending => false,
  };

  /// Logs in to [userId], as every way of logging in ends. A key identity
  /// comes with its [key], with which the core library fetches the
  /// account's other keys on its own. A regular account that is not new
  /// ([isNew]) has to bring them over, and [recovery] says what it has set
  /// up for that. The messages of an account that was here before are still
  /// there. Its keys were those of that login, and the core library goes on
  /// with them by itself when the user only had to log in again and the
  /// account is on no other phone. Of a key identity this phone also still
  /// knows how far replacing its key is, and what the user has not read yet.
  void signIn(
    String userId, {
    int? key,
    bool isNew = false,
    RecoveryState recovery = RecoveryState.missing,
    LoginIdentity identity = defaultIdentity,
  }) {
    final SessionState(userId: before, :reason) = session.value;
    if (before != null && before != userId) throw MockLoginErrors.otherAccount;
    final hasKeys =
        before != null &&
        reason == SessionReason.logInAgain &&
        !inUseElsewhere.contains(userId) &&
        security.value.encryption != EncryptionState.notHeld;
    _hadMessages = before != null;
    login = Object();
    this.key = key;
    keyWithoutArchive = null;
    if (key != null) waitingKey = null;
    loginIdentity = key == null ? identity : const LoginIdentity.key();
    session.value = SessionState(
      phase: inUseElsewhere.contains(userId)
          ? SessionPhase.takeoverPending
          : SessionPhase.signedIn,
      userId: userId,
    );
    if (before == null) {
      profile.value = profiles[userId] ??= OwnProfile(userId: userId);
      _renewArchive();
    }
    final onItsOwn = key != null || isNew || hasKeys;
    final known = key != null && before != null ? security.value : null;
    const isOver = {
      SecurityAlert.identityReplaced,
      SecurityAlert.keyUnreadable,
    };
    security.value = SecurityState(
      keyIdentity: key != null,
      encryption: onItsOwn
          ? EncryptionState.settingUp
          : EncryptionState.notHeld,
      recovery: key != null
          ? RecoveryState.identityBackup
          : hasKeys
          ? security.value.recovery
          : recovery,
      keyReplacement: known?.keyReplacement ?? KeyReplacement.none,
      alerts: [
        for (final alert in known?.alerts ?? const <SecurityAlert>[])
          if (!isOver.contains(alert)) alert,
      ],
    );
    if (onItsOwn && !holdSetUp) {
      updateSecurity(encryption: EncryptionState.ready);
    }
  }

  /// The operator of the server suspends the account now, as [suspension]
  /// says, or with `null` ends that. The phone stays logged in.
  void suspend(AccountSuspension? suspension) {
    final now = session.value;
    session.value = SessionState(
      phase: suspension == null ? SessionPhase.signedIn : SessionPhase.readOnly,
      userId: now.userId,
      reason: suspension == null ? null : SessionReason.accountSuspended,
      newPhone: now.newPhone,
      suspension: suspension,
    );
  }

  /// A suspension that begins now, or [ago], with the usual time to appeal.
  /// Without [reason] and [message] the operator has given neither.
  static AccountSuspension suspension({
    ReportReason? reason,
    String? message,
    Duration ago = Duration.zero,
  }) {
    final since = clock.now().subtract(ago);
    return AccountSuspension(
      sinceMs: since.millisecondsSinceEpoch,
      appealUntilMs: since.add(const Duration(days: 30)).millisecondsSinceEpoch,
      reason: reason,
      message: message,
    );
  }

  /// The account cannot be used on this phone any more, or not as it was,
  /// for [reason]. Its messages stay, unless nobody can read them, or the
  /// login that is over was the first one here or was not to keep them
  /// ([keepMessages]). Its key stays, too: where nothing else does it is the
  /// [waitingKey], as this phone may be the only one that has it. A suspended
  /// account is the one that stays logged in ([suspend]). What the operator
  /// said about that stays where they may have closed the account since.
  void endSession(SessionReason reason, {bool keepMessages = true}) {
    if (reason == SessionReason.accountSuspended) return suspend(suspension());
    final phase = switch (reason) {
      SessionReason.loggedOut ||
      SessionReason.logInAgain ||
      SessionReason.deviceGone ||
      SessionReason.accountStopped ||
      SessionReason.accountGone ||
      SessionReason.accountSuspended => SessionPhase.readOnly,
      SessionReason.accountDeleted =>
        keepMessages ? SessionPhase.readOnly : SessionPhase.signedOut,
      SessionReason.takeoverEnded =>
        _hadMessages && keepMessages
            ? SessionPhase.readOnly
            : SessionPhase.signedOut,
      SessionReason.archiveKeyMissing ||
      SessionReason.archiveDamaged ||
      SessionReason.archiveTooNew => SessionPhase.archiveUnavailable,
    };
    if (phase != SessionPhase.readOnly) {
      final (left, userId) = (key, session.value.userId);
      final bringBack = userId == null ? null : _remembered();
      _forgetAccount();
      if (phase == SessionPhase.archiveUnavailable) {
        keyWithoutArchive = left;
        security.value = _securityOf(_withoutAccount, left);
        if (reason == SessionReason.archiveDamaged && bringBack != null) {
          _bringBack = bringBack;
          archive.value = const ArchiveState(damaged: true);
        }
      } else if (left != null) {
        waitingKey = MockNewKey(
          phone: this,
          userId: userId!,
          key: left,
          isRegistered: true,
        );
      }
    }
    session.value = SessionState(
      phase: phase,
      userId: phase == SessionPhase.readOnly ? session.value.userId : null,
      reason: reason,
      suspension: switch (reason) {
        SessionReason.accountStopped =>
          session.value.suspension ?? suspension(ago: const Duration(days: 31)),
        SessionReason.accountGone => session.value.suspension,
        _ => null,
      },
    );
  }

  /// Deletes everything of the account from this phone.
  void removeAccount() {
    _forgetAccount();
    session.value = const SessionState(phase: SessionPhase.signedOut);
  }

  /// What can be read of the archive is saved, and all but what is [lost] is
  /// back. With [endsLogin] that is something the core library itself kept,
  /// and the user has to log in again.
  void repair({ArchiveLosses? lost, bool endsLogin = false}) {
    _bringBack?.call();
    archive.value = ArchiveState(damaged: false, lost: lost);
    if (endsLogin && session.value.isLoggedIn) {
      endSession(SessionReason.logInAgain);
    }
  }

  /// What brings back the account as it is now.
  void Function() _remembered() {
    final MockPhone(
      :session,
      :key,
      :recoverySecret,
      :loginIdentity,
      :profile,
      :settings,
      :security,
    ) = this;
    final (sessionNow, profileNow) = (session.value, profile.value);
    final (settingsNow, securityNow) = (settings.value, security.value);
    final secrets = {...knownSecrets};
    return () {
      _renewArchive();
      this
        ..key = key
        ..keyWithoutArchive = null
        ..recoverySecret = recoverySecret
        ..loginIdentity = loginIdentity;
      knownSecrets.addAll(secrets);
      profile.value = profileNow;
      settings.value = settingsNow;
      security.value = securityNow;
      session.value = sessionNow;
    };
  }

  /// The archive is a new one, or there is none.
  void _renewArchive() {
    _bringBack = null;
    archive.value = const ArchiveState(damaged: false);
  }

  void _forgetAccount() {
    _renewArchive();
    key = null;
    keyWithoutArchive = null;
    recoverySecret = null;
    knownSecrets.clear();
    loginIdentity = null;
    profile.value = null;
    settings.value = MockSettingsApi.withoutAccount(settings.value);
    security.value = _securityOf(_withoutAccount, null);
  }

  static const _withoutAccount = SessionState(phase: SessionPhase.signedOut);

  /// Another phone takes the account over from this one right now, or with
  /// `null` does not any more.
  void showNewPhone(NewPhone? newPhone) {
    final now = session.value;
    session.value = SessionState(
      phase: now.phase,
      userId: now.userId,
      reason: now.reason,
      newPhone: newPhone,
      suspension: now.suspension,
    );
  }

  /// The server called [name], which answers unless [serverError] or the
  /// server's own error says otherwise.
  MockServer server(String name) {
    throwServerError();
    final server = servers[name];
    if (server == null) throw MockErrors.offline;
    final error = server.error;
    if (error != null) throw error;
    return server;
  }

  /// The server of the account on this phone.
  MockServer? get ownServer {
    final userId = session.value.userId;
    return userId == null ? null : servers[serverOf(userId)];
  }

  /// The account on this phone as its server has it; `null` for a key
  /// identity, and without an account.
  MockAccount? get account => ownServer?.accounts[loginIdentity];

  /// The server where [key] is an account.
  String serverWithKey(int key) => serverOf(
    serverKeys.entries.firstWhere((entry) => entry.value.contains(key)).key,
  );

  /// Logs in to the account that has [key] on [server], which the user has
  /// brought along: not while one that is not registered waits, nor while that
  /// of another account is here.
  void signInWithBackup(int key, String server) {
    final noAccount = session.value.phase == SessionPhase.signedOut;
    final waiting = noAccount ? waitingKey : null;
    final here = waiting?.key ?? keyWithoutArchive;
    if (waiting?.isRegistered == false ||
        (here != null && !_isFollowedBy(here, key))) {
      throw MockSecurityErrors.keyIdentityExists;
    }
    signInWithKey(key, server);
  }

  /// Whether an account has replaced the key [here] with [key], if it is not
  /// the same one.
  bool _isFollowedBy(int here, int key) =>
      here == key ||
      serverKeys.values.any(
        (keys) => keys.skipWhile((k) => k != here).contains(key),
      );

  /// Logs in to the account that has [key] on [server].
  void signInWithKey(int key, String server) {
    throwServerError();
    for (final MapEntry(key: userId, value: keys) in serverKeys.entries) {
      if (serverOf(userId) != server || !keys.contains(key)) continue;
      checkExists(userId);
      if (keys.last != key) throw MockKeyIdentityErrors.superseded;
      return signIn(userId, key: key);
    }
    throw MockKeyIdentityErrors.notRegistered;
  }

  /// Fails when the account [userId] is one of [deactivated]. When it is the
  /// one here, it can only be read from now on.
  void checkExists(String userId) {
    if (!deactivated.contains(userId)) return;
    final now = session.value;
    if (now.userId == userId && now.reason != SessionReason.accountDeleted) {
      endSession(SessionReason.accountGone);
    }
    throw MockLoginErrors.deactivated;
  }

  /// The server an account is on.
  static String serverOf(String userId) =>
      userId.substring(userId.indexOf(':') + 1);

  /// A key that nobody has yet.
  int freshKey() {
    final taken = {for (final keys in serverKeys.values) ...keys};
    for (var key = 0; key < MockMnemonics.keys; key++) {
      if (!taken.contains(key)) return key;
    }
    throw StateError('the mock has no more keys');
  }

  /// Throws unless this phone is logged in.
  void requireSession() {
    if (!session.value.isLoggedIn) throw MockErrors.noSession;
  }

  /// Throws unless this phone is logged in to an account that is not
  /// suspended, as everything takes that others see.
  void requireStanding() {
    requireSession();
    if (session.value.isSuspended) throw MockErrors.suspended;
  }

  /// Throws [serverError], if any.
  void throwServerError() {
    final error = serverError;
    if (error != null) throw error;
  }

  /// Whether [password] will do as a new one, by the rules of the core
  /// library.
  static NewPasswordCheck checkNewPassword(String password) {
    final characters = password.trim().runes.toList();
    if (characters.length < 12) return NewPasswordCheck.tooShort;
    final digitsOnly = RegExp(
      r'^\p{N}+$',
      unicode: true,
    ).hasMatch(password.trim());
    return digitsOnly || characters.toSet().length <= 2
        ? NewPasswordCheck.tooSimple
        : NewPasswordCheck.fine;
  }

  /// Throws when [password] will not do as a new one.
  static void requireStrong(String password) {
    if (checkNewPassword(password) != NewPasswordCheck.fine) {
      throw MockSecurityErrors.passwordWeak;
    }
  }

  /// Writes a key file.
  void writeKeyFile(
    String path,
    String password, {
    required String userId,
    required int key,
  }) {
    requireStrong(password);
    files[path] = MockBackup(
      userId: userId,
      password: password,
      key: key,
      keyFile: true,
    );
  }

  /// Opens the file at [path], as `BackupApi.openBackup` does.
  MockBackup openFile(String path, String password) {
    final file = files[path];
    if (file == null) throw MockErrors.notFound;
    final error = file.openError;
    if (error != null) throw error;
    if (file.password.trim() != password.trim()) {
      throw MockBackupErrors.wrongPassword;
    }
    return file;
  }

  /// Finds out what [originOf] says, and gives the login that knows it now.
  /// While this phone does not hold the encryption identity of its regular
  /// account, it asks the server for that.
  Object checkOrigin() {
    requireSession();
    if (key == null && security.value.encryption != EncryptionState.ready) {
      throwServerError();
    }
    return login;
  }

  /// Who wrote [file], as far as this phone can tell: not at all without a
  /// login.
  BackupOrigin originOf(MockBackup file) {
    final now = session.value;
    if (!now.isLoggedIn || now.userId != file.userId) {
      return BackupOrigin.unknown;
    }
    if (key == null) {
      return file.encryptionIdentity == encryptionIdentity
          ? BackupOrigin.own
          : BackupOrigin.unknown;
    }
    return switch (checkKey(file.key)) {
      KeyBackupCheck.current => BackupOrigin.own,
      KeyBackupCheck.earlier => BackupOrigin.beforeKeyReplacement,
      KeyBackupCheck.next || KeyBackupCheck.other => BackupOrigin.unknown,
    };
  }

  /// Whether [key] is one of the key identity that is logged in.
  KeyBackupCheck checkKey(int? key) {
    if (key == this.key) return KeyBackupCheck.current;
    final keys = serverKeys[session.value.userId] ?? const [];
    return keys.contains(key) ? KeyBackupCheck.earlier : KeyBackupCheck.other;
  }
}

/// The mock of [NewKey]: the words of [key], in [language].
class MockNewKey with MockOpaque implements NewKey {
  MockNewKey({
    required this._phone,
    required this._userId,
    required this.key,
    this.language = MnemonicLanguage.english,
    this.isRegistered = false,
    bool isBackedUp = false,
  }) : isBackedUp = isBackedUp || isRegistered;

  /// The positions that [quiz] asks for, one after the other; round again
  /// at the end.
  static const quizzes = [
    [2, 6, 11],
    [1, 5, 9],
    [4, 7, 12],
    [3, 8, 10],
  ];

  final MockPhone _phone;
  final String _userId;

  /// The key ([MockMnemonics]).
  final int key;

  /// The language of its words.
  final MnemonicLanguage language;

  /// What [registered] answers. Its account is one of
  /// [MockPhone.serverKeys] then.
  final bool isRegistered;

  /// What [backedUp] answers.
  bool isBackedUp;

  int _quiz = 0;

  /// The positions that [quiz] asks for now, and their words.
  List<int> get quizPositions => quizzes[_quiz % quizzes.length];

  /// The right answer to [quiz].
  List<String> get quizAnswer {
    final words = MockMnemonics.words(key, language: language);
    return [for (final position in quizPositions) words[position - 1]];
  }

  @override
  String userId() => _userId;

  @override
  String serverName() => MockPhone.serverOf(_userId);

  @override
  bool registered() => isRegistered;

  @override
  Future<bool> backedUp() async => isBackedUp;

  @override
  Future<List<String>> words() async {
    if (isBackedUp) throw MockErrors.notFound;
    return MockMnemonics.words(key, language: language);
  }

  @override
  Future<Uint32List> quiz() async => Uint32List.fromList(quizPositions);

  @override
  Future<bool> answerQuiz({required List<String> words}) async {
    final expected = quizAnswer;
    if (words.length != expected.length) throw MockErrors.invalidInput;
    for (final (i, word) in words.indexed) {
      final read = MockMnemonics.read(word);
      if (read.length != 1 || read.single != expected[i]) {
        _quiz++;
        return false;
      }
    }
    isBackedUp = true;
    return true;
  }

  @override
  Future<void> saveKeyFile({
    required String path,
    required String password,
  }) async => _phone.writeKeyFile(path, password, userId: _userId, key: key);

  @override
  Future<bool> checkKeyFile({
    required String path,
    required String password,
  }) async {
    if (_phone.openFile(path, password).key != key) return false;
    isBackedUp = true;
    return true;
  }
}

/// The mock of [DeviceVerification]. The test plays the other phone with
/// [accept], [confirmOnOther] and [end].
class MockDeviceVerification with MockOpaque implements DeviceVerification {
  MockDeviceVerification._(VerificationState first, {required this._onDone})
    : _states = MockProgression(
        first,
        isLast: (state) =>
            state is VerificationState_Done || state is VerificationState_Ended,
      );

  /// The emoji that both phones show.
  static const emoji = [
    VerificationEmoji(symbol: '🐶', number: 0),
    VerificationEmoji(symbol: '🌳', number: 16),
    VerificationEmoji(symbol: '🎂', number: 28),
    VerificationEmoji(symbol: '☂️', number: 37),
    VerificationEmoji(symbol: '🔑', number: 47),
    VerificationEmoji(symbol: '🚀', number: 54),
    VerificationEmoji(symbol: '📌', number: 63),
  ];

  static const _compare = VerificationState.compare(emoji: emoji);

  final MockProgression<VerificationState> _states;
  final void Function() _onDone;
  bool _otherConfirmed = false;

  /// Where it stands.
  VerificationState get state => _states.value;

  /// The other phone accepts, and both show the [emoji].
  void accept() {
    if (state is VerificationState_Waiting) _states.value = _compare;
  }

  /// The user says on the other phone that the emoji are the same.
  void confirmOnOther() {
    _otherConfirmed = true;
    if (state is VerificationState_WaitingForOther) _finish();
  }

  /// It ends without a result: cancelled on the other phone, or because it
  /// took too long; or the user said there that the emoji differ.
  void end({bool differed = false}) =>
      _states.value = VerificationState.ended(differed: differed);

  void _finish() {
    if (_states.ended) return;
    _onDone();
    _states.value = const VerificationState.done();
  }

  @override
  Stream<VerificationState> states() => _states.stream();

  @override
  Future<void> confirm({required bool same}) async {
    if (state is! VerificationState_Compare) throw MockErrors.invalidInput;
    if (!same) {
      end(differed: true);
    } else if (_otherConfirmed) {
      _finish();
    } else {
      _states.value = const VerificationState.waitingForOther();
    }
  }

  @override
  Future<void> cancel() async => end();

  @override
  void dispose() {
    end();
    super.dispose();
  }
}

/// The mock of [SecurityApi], on fake data in memory. WP4 adds a fake here
/// for every function it gives the Rust object.
///
/// The account, its state and its key are those of [phone]. Tests seed
/// [deviceList] and [contacts], and play other phones with
/// [verificationRequested] and the [MockDeviceVerification]s in
/// [verifications]. What needs the user to be verified once more waits in
/// [reauths]. Replacing the key runs through by itself, unless
/// [holdKeyReplacement] is set: the tests then drive [keyReplacementTask], and
/// when that has ended before the key is in place, [goOnReplacingKey] is the
/// phone that goes on by itself.
class MockSecurityApi with MockOpaque implements SecurityApi {
  MockSecurityApi({
    List<AccountDevice> devices = const [],
    Map<ContactRef, ContactIdentity>? contacts,
    List<VerificationRequest> requests = const [],
  }) : deviceList = [...devices],
       contacts = contacts ?? {},
       _requests = MockValue(requests);

  /// The recovery keys that [generateRecoveryKey] gives begin with this.
  static const recoveryKeyStart = 'EsMo ckRe cove ryKe yFor Test sOnl yABc';

  /// The phone; [MockUsirApp] puts its own here.
  MockPhone phone = MockPhone();

  /// The devices of the account, in any order.
  final List<AccountDevice> deviceList;

  /// The identities of contacts, by what the app asks for.
  final Map<ContactRef, ContactIdentity> contacts;

  /// The accounts behind those [contacts] whose identity does not say it,
  /// as with members of communities.
  final Map<ContactRef, String> accounts = {};

  /// The links that name another identity than the servers show.
  final Set<String> mismatchedLinks = {};

  /// The accounts whose QR code does not fit what the servers show.
  final Set<String> impostors = {};

  /// Takes every account that the user confirmed or verified in person;
  /// [MockUsirApp] lets the private chats with it go on.
  void Function(String userId)? onTrusted;

  /// Takes every account whose QR code did not fit when the user scanned it
  /// in person; [MockUsirApp] lets the private chats with it wait.
  void Function(String userId)? onDoubted;

  /// The new key that waits.
  MockNewKey? replacementKey;

  /// Set by a test when this phone can no longer read the new key: all that
  /// is left to do with it is [discardNewKey].
  bool newKeyIsLost = false;

  /// Whether [replaceKey] waits for the test.
  bool holdKeyReplacement = false;

  /// The task of the last [replaceKey].
  MockTaskHandle? keyReplacementTask;

  /// The verifications started or accepted so far, the latest last.
  final List<MockDeviceVerification> verifications = [];

  /// Takes each of them as it begins, for a test with two phones.
  void Function(MockDeviceVerification verification)? onVerification;

  /// The second verifications the app was asked for so far, the latest
  /// last.
  final List<MockReauth> reauths = [];

  final MockValue<List<VerificationRequest>> _requests;
  final Set<String> _recoveryKeys = {};
  int _generated = 0;

  /// The requests of other phones that wait for an answer.
  List<VerificationRequest> get requests => _requests.value;

  /// Another phone of the account asks to be verified.
  void verificationRequested(VerificationRequest request) =>
      _requests.value = [...requests, request];

  /// The other phone withdrew its request, or it waited too long.
  void verificationWithdrawn(String requestId) => _requests.value = [
    for (final request in requests)
      if (request.requestId != requestId) request,
  ];

  /// The account that [contact] is of; throws when the mock knows none.
  String accountOf(ContactRef contact) =>
      switch (contact) {
        ContactRef_User(:final userId) => userId,
        _ => accounts[contact] ?? contacts[contact]?.userId,
      } ??
      (throw MockErrors.notFound);

  /// The user verified [userId] in person, as `UsirApp.openLink` does with
  /// [LinkEntry.inPersonScan].
  void verifyInPerson(String userId) {
    phone.throwServerError();
    const newer = ContactIdentityState.warning(
      reason: WarningReason.updateNeeded,
    );
    if (contacts.entries.any(
      (known) =>
          userId == (accounts[known.key] ?? known.value.userId) &&
          known.value.state == newer,
    )) {
      throw MockSecurityErrors.inPersonNewerVersion;
    }
    contacts[ContactRef.user(userId: userId)] ??= ContactIdentity(
      userId: userId,
      kind: AccountKind.regular,
      state: const ContactIdentityState.fine(),
      verifiedInPerson: false,
      linkMismatch: false,
      notAsScanned: false,
    );
    if (impostors.contains(userId)) {
      _doubt(userId);
      throw MockSecurityErrors.inPersonMismatch;
    }
    _trust(userId, inPerson: true);
  }

  /// Nothing is wrong any more with the account [userId], whatever the app
  /// asks for it by.
  void _trust(String userId, {required bool inPerson}) {
    _updateAccount(userId, (known) => _fine(known, inPerson: inPerson));
    onTrusted?.call(userId);
  }

  /// The phone remembers that the user scanned another identity than the
  /// servers show of the account [userId].
  void _doubt(String userId) {
    _updateAccount(userId, _doubted);
    onDoubted?.call(userId);
  }

  void _updateAccount(
    String userId,
    ContactIdentity Function(ContactIdentity known) update,
  ) => contacts.updateAll(
    (contact, known) =>
        userId == (accounts[contact] ?? known.userId) ? update(known) : known,
  );

  static ContactIdentity _fine(
    ContactIdentity known, {
    required bool inPerson,
  }) => ContactIdentity(
    userId: known.userId,
    kind: known.kind,
    state: const ContactIdentityState.fine(),
    verifiedInPerson: inPerson,
    linkMismatch: false,
    notAsScanned: false,
  );

  static ContactIdentity _doubted(ContactIdentity known) {
    // Where something else is wrong, the state goes on saying that.
    final (state, shown) = switch (known.state) {
      ContactIdentityState_Fine() || ContactIdentityState_Unconfirmed() => (
        ContactIdentityState.changed(
          change: const IdentityChange.notAsScanned(),
          wasVerifiedInPerson: known.verifiedInPerson,
        ),
        known.shown ?? 'mock-shown-identity',
      ),
      final other => (other, known.shown),
    };
    return ContactIdentity(
      userId: known.userId,
      kind: known.kind,
      state: state,
      verifiedInPerson: false,
      linkMismatch: false,
      notAsScanned: true,
      shown: shown,
      detail: known.detail,
    );
  }

  @override
  Stream<SecurityState> securityState() => phone.security.stream();

  @override
  Future<void> dismissAlert({required SecurityAlert alert}) async {
    const dismissible = {
      SecurityAlert.oldKeyUsed,
      SecurityAlert.earlierMessagesLost,
      SecurityAlert.identityRebuilt,
      SecurityAlert.keyReplaced,
      // The core library brings it back after 30 days.
      SecurityAlert.recoveryMissing,
    };
    if (dismissible.contains(alert)) phone.settle({alert});
  }

  @override
  Stream<OwnLink> ownLink() => phone.security.stream().map(_ownLink).distinct();

  OwnLink _ownLink(SecurityState state) {
    final userId = phone.session.value.userId;
    if (userId == null ||
        state.encryption != EncryptionState.ready ||
        // The current key belongs into the link.
        state.alerts.contains(SecurityAlert.keyUnreadable)) {
      return const OwnLink(showQrCode: false);
    }
    final masterKey = 'mock-master-key-${phone.encryptionIdentity}'.padRight(
      43,
      'A',
    );
    final key = phone.key;
    final currentKey = key == null
        ? ''
        : '/${'mock-current-key-$key'.padRight(43, 'A')}';
    return OwnLink(
      link:
          'https://${UsirConstants.websiteDomain}/u#$userId/$masterKey$currentKey',
      showQrCode:
          state.keyReplacement != KeyReplacement.underWay &&
          !state.alerts.contains(SecurityAlert.keyLeaked) &&
          !state.alerts.contains(SecurityAlert.identityReplaced),
    );
  }

  @override
  NewPasswordCheck checkNewPassword({required String password}) =>
      MockPhone.checkNewPassword(password);

  @override
  String generatePassword() => 'mock-password-${++_generated}-xyz';

  @override
  String generateRecoveryKey() {
    final number = (++_generated).toString().padLeft(4, '0');
    final key = '$recoveryKeyStart $number';
    _recoveryKeys.add(MockPhone.plainSecret(key));
    return key;
  }

  /// What setting up [secret] makes of the account's recovery.
  RecoveryState _newRecovery(String secret) {
    if (_recoveryKeys.contains(MockPhone.plainSecret(secret))) {
      return RecoveryState.key;
    }
    MockPhone.requireStrong(secret);
    return RecoveryState.password;
  }

  @override
  Future<void> setRecovery({required String secret}) async {
    if (phone.key != null) throw MockErrors.unsupported;
    if (phone.security.value.encryption != EncryptionState.ready) {
      throw MockSecurityErrors.crossSigningNotHeld;
    }
    final recovery = _newRecovery(secret);
    final known = phone.knownSecrets[MockPhone.plainSecret(secret)];
    // It could bring an identity from before back.
    if (known != null && known != phone.encryptionIdentity && !_isSet(secret)) {
      throw MockSecurityErrors.recoverySecretReused;
    }
    phone
      ..throwServerError()
      ..updateSecurity(recovery: recovery)
      ..settle({SecurityAlert.recoveryMissing});
    _keepInMind(phone.recoverySecret);
    _remember(secret, recovery);
  }

  /// Whether [secret] is what recovers the account now.
  bool _isSet(String secret) => switch (phone.recoverySecret) {
    final now? => MockPhone.plainSecret(now) == MockPhone.plainSecret(secret),
    null => false,
  };

  /// [secret] opens the copy of the account's keys from now on, on every
  /// phone that logs in to it.
  void _remember(String secret, RecoveryState recovery) {
    phone
      ..recoverySecret = secret
      ..account?.recoverySecret = secret
      ..account?.recovery = recovery;
    _keepInMind(secret);
  }

  /// The user has had [secret] with the present encryption identity.
  void _keepInMind(String? secret) {
    if (secret == null) return;
    final known = {MockPhone.plainSecret(secret): phone.encryptionIdentity};
    phone
      ..knownSecrets.addAll(known)
      ..account?.knownSecrets.addAll(known);
  }

  @override
  Future<Reauth?> resetIdentity({String? secret}) async {
    _throwIfUnderWay();
    if (phone.key != null) {
      if (secret != null) throw MockErrors.invalidInput;
      phone.requireStanding();
      // Somebody who has the key opens the new identity with it, and after a
      // replacement of the key only another one brings a new identity.
      final keys = phone.serverKeys[phone.session.value.userId] ?? const [];
      if (keys.length > 1 ||
          phone.security.value.alerts.contains(SecurityAlert.keyLeaked)) {
        throw MockErrors.unsupported;
      }
      phone.throwServerError();
      _newIdentity(RecoveryState.identityBackup);
      return null;
    }
    if (secret == null) throw MockErrors.invalidInput;
    if (_isSet(secret) ||
        phone.knownSecrets.containsKey(MockPhone.plainSecret(secret))) {
      throw MockSecurityErrors.recoverySecretReused;
    }
    final recovery = _newRecovery(secret);
    phone.throwServerError();
    return _reauth(() {
      _keepInMind(phone.recoverySecret);
      _newIdentity(recovery);
      _remember(secret, recovery);
    });
  }

  void _newIdentity(RecoveryState recovery) {
    for (final (i, device) in deviceList.indexed) {
      if (!device.thisPhone) deviceList[i] = _signed(device, false);
    }
    phone
      ..encryptionIdentity += 1
      ..account?.encryptionIdentity = phone.encryptionIdentity
      ..updateSecurity(encryption: EncryptionState.ready, recovery: recovery)
      ..settle({SecurityAlert.identityReplaced, SecurityAlert.recoveryMissing});
  }

  MockReauth _reauth(void Function() goOn) {
    final reauth = MockReauth(goOn, phone: phone);
    reauths.add(reauth);
    return reauth;
  }

  static AccountDevice _signed(AccountDevice device, bool verified) =>
      AccountDevice(
        deviceId: device.deviceId,
        name: device.name,
        thisPhone: device.thisPhone,
        takingOver: device.takingOver,
        verified: verified,
        lastSeenAtMs: device.lastSeenAtMs,
      );

  @override
  Future<List<AccountDevice>> devices() async {
    phone.throwServerError();
    return [...deviceList]..sort((a, b) {
      if (a.thisPhone != b.thisPhone) return a.thisPhone ? -1 : 1;
      return (b.lastSeenAtMs ?? 0).compareTo(a.lastSeenAtMs ?? 0);
    });
  }

  @override
  Future<Reauth?> removeDevice({required String deviceId}) async {
    phone.throwServerError();
    final device = deviceList.where((d) => d.deviceId == deviceId).firstOrNull;
    if (device == null) throw MockErrors.notFound;
    if (device.thisPhone) throw MockErrors.invalidInput;
    void remove() {
      deviceList.removeWhere((d) => d.deviceId == deviceId);
      if (phone.session.value.newPhone?.deviceId == deviceId) {
        phone.showNewPhone(null);
      }
    }

    if (phone.key == null) return _reauth(remove);
    remove();
    return null;
  }

  @override
  Future<DeviceVerification> startVerification() async {
    phone.throwServerError();
    if (!deviceList.any((d) => !d.thisPhone && d.verified)) {
      throw MockErrors.notFound;
    }
    return _verification(
      const VerificationState.waiting(),
      () => phone.updateSecurity(encryption: EncryptionState.ready),
    );
  }

  MockDeviceVerification _verification(
    VerificationState first,
    void Function() onDone,
  ) {
    final verification = MockDeviceVerification._(first, onDone: onDone);
    verifications.add(verification);
    onVerification?.call(verification);
    return verification;
  }

  @override
  Stream<List<VerificationRequest>> verificationRequests() =>
      _requests.stream();

  @override
  Future<DeviceVerification> acceptVerification({
    required String requestId,
  }) async {
    phone.throwServerError();
    final request = requests.where((r) => r.requestId == requestId).firstOrNull;
    if (request == null) throw MockErrors.notFound;
    verificationWithdrawn(requestId);
    return _verification(MockDeviceVerification._compare, () {
      final i = deviceList.indexWhere((d) => d.deviceId == request.deviceId);
      if (i >= 0) deviceList[i] = _signed(deviceList[i], true);
    });
  }

  @override
  Future<void> declineVerification({required String requestId}) async =>
      verificationWithdrawn(requestId);

  @override
  Future<ContactIdentity> contactIdentity({
    required ContactRef contact,
    String? link,
  }) async {
    phone.throwServerError();
    final known = _contact(contact);
    return link == null ? known : _seenWith(known, link);
  }

  ContactIdentity _contact(ContactRef contact) =>
      contacts[contact] ?? (throw MockErrors.notFound);

  ContactIdentity _seenWith(ContactIdentity known, String link) =>
      ContactIdentity(
        userId: known.userId,
        kind: known.kind,
        state: known.state,
        verifiedInPerson: known.verifiedInPerson,
        linkMismatch: mismatchedLinks.contains(link),
        notAsScanned: known.notAsScanned,
        shown: known.shown,
        detail: known.detail,
      );

  @override
  Future<ContactIdentity> confirmContact({
    required ContactRef contact,
    required String shown,
  }) async {
    phone.throwServerError();
    final known = _contact(contact);
    if (known.shown == null) throw MockSecurityErrors.notConfirmable;
    if (known.shown != shown) throw MockSecurityErrors.checkChanged;
    contacts[contact] = _fine(known, inPerson: false);
    final userId = accounts[contact] ?? known.userId;
    if (userId != null) _trust(userId, inPerson: false);
    return contacts[contact]!;
  }

  /// The key of the account that is logged in.
  int _key() => phone.key ?? (throw MockSecurityErrors.noKeyIdentity);

  /// Whose key a backup with [key] holds.
  KeyBackupCheck _backupOf(int key) =>
      key == replacementKey?.key ? KeyBackupCheck.next : phone.checkKey(key);

  @override
  Future<KeyBackupCheck> checkMnemonicBackup({required String mnemonic}) async {
    _key();
    final key = MockMnemonics.keyOf(mnemonic);
    _askWhichKeyIsPresent();
    return _backupOf(key);
  }

  @override
  Future<KeyBackupCheck> checkKeyFile({
    required String path,
    required String password,
  }) async {
    _key();
    final file = phone.openFile(path, password);
    final key = file.key;
    if (key == null) throw MockBackupErrors.noKey;
    _askWhichKeyIsPresent();
    return _backupOf(key);
  }

  /// Fails like the server: a phone that cannot read its key may not know
  /// itself which one the account has now.
  void _askWhichKeyIsPresent() {
    final alerts = phone.security.value.alerts;
    if (alerts.contains(SecurityAlert.keyUnreadable)) phone.throwServerError();
  }

  @override
  Future<void> saveKeyFile({
    required String path,
    required String password,
  }) async => phone.writeKeyFile(
    path,
    password,
    key: _key(),
    userId: phone.session.value.userId!,
  );

  @override
  Future<NewKey> prepareKeyReplacement({
    required MnemonicLanguage language,
  }) async {
    _key();
    _throwIfUnderWay();
    if (_waitingKey != null) throw MockSecurityErrors.keyIdentityExists;
    phone.updateSecurity(keyReplacement: KeyReplacement.prepared);
    return replacementKey = MockNewKey(
      phone: phone,
      userId: phone.session.value.userId!,
      key: phone.freshKey(),
      language: language,
    );
  }

  void _throwIfUnderWay() {
    if (phone.security.value.keyReplacement == KeyReplacement.underWay) {
      throw MockSecurityErrors.keyRotationUnderWay;
    }
  }

  /// The new key, while the account does not have it.
  MockNewKey? get _waitingKey => switch (phone.security.value.keyReplacement) {
    KeyReplacement.prepared => replacementKey,
    KeyReplacement.none || KeyReplacement.underWay => null,
  };

  @override
  Future<NewKey?> newKey() async {
    final key = _waitingKey;
    if (key != null && newKeyIsLost) {
      throw MockSecurityErrors.keyIdentityUnreadable;
    }
    return key;
  }

  @override
  Future<void> discardNewKey() async {
    _throwIfUnderWay();
    if (_waitingKey == null) return;
    replacementKey = null;
    phone.updateSecurity(keyReplacement: KeyReplacement.none);
  }

  /// The mock takes the first progress that the task reports for the server
  /// having been told.
  @override
  Future<TaskHandle> replaceKey() async {
    final next = replacementKey;
    if (next == null ||
        phone.security.value.keyReplacement == KeyReplacement.none) {
      throw MockErrors.notFound;
    }
    if (!next.isBackedUp) throw MockSecurityErrors.backupUnchecked;
    final task = keyReplacementTask = MockTaskHandle();
    task.progress().forEach((_) {
      if (_waitingKey != next) return;
      phone.updateSecurity(keyReplacement: KeyReplacement.underWay);
    }).ignore();
    task.wait().then((_) => goOnReplacingKey()).ignore();
    if (newKeyIsLost) {
      scheduleMicrotask(
        () => task.finish(MockSecurityErrors.keyIdentityUnreadable),
      );
    } else if (!holdKeyReplacement) {
      scheduleMicrotask(() {
        for (final stage in const ['submit', 'identity', 'messages']) {
          task.report(TaskProgress(done: BigInt.one, stage: stage));
        }
        task.finish(phone.serverError);
      });
    }
    return task;
  }

  /// The new key is in place, and everything goes with it. Nothing when it
  /// was before.
  void goOnReplacingKey() {
    final key = replacementKey?.key;
    if (key == null) return;
    phone.serverKeys[phone.session.value.userId]?.add(key);
    phone.key = key;
    replacementKey = null;
    deviceList.removeWhere((d) => !d.thisPhone);
    phone.showNewPhone(null);
    _newIdentity(RecoveryState.identityBackup);
    const isOver = {SecurityAlert.keyLeaked, SecurityAlert.keyReplaced};
    phone.updateSecurity(
      keyReplacement: KeyReplacement.none,
      alerts: [
        for (final alert in phone.security.value.alerts)
          if (!isOver.contains(alert)) alert,
        SecurityAlert.keyReplaced,
      ],
    );
  }
}
