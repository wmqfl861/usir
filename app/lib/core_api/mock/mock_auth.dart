// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:math' show max;

import 'package:clock/clock.dart';

import '../../generated/usir_error_codes.g.dart';
import '../generated/api/app.dart';
import '../generated/api/auth.dart';
import '../generated/api/error.dart';
import '../generated/api/security.dart';
import '../generated/api/task.dart';
import '../session.dart';
import 'mock_security.dart';
import 'mock_server.dart';
import 'mock_support.dart';
import 'mock_task.dart';

/// The errors of signing up and in with a key identity that [MockAuthApi]
/// throws besides those of every module ([MockErrors]), [MockLoginErrors]
/// and [MockSecurityErrors]: codes of the server, as
/// `core/usir-ffi/src/api/auth.rs` lists them.
abstract final class MockKeyIdentityErrors {
  /// No account of the server has this key.
  static const notRegistered = UsirError(
    kind: ErrorKind.notFound,
    code: UsirErrorCodes.authKeyNotRegistered,
    message: 'no account of this server has this key (mock core)',
  );

  /// The account has replaced this key.
  static const superseded = UsirError(
    kind: ErrorKind.unauthorized,
    code: UsirErrorCodes.authKeySuperseded,
    message: 'the account has replaced this key (mock core)',
  );

  /// The words are those of a key that has replaced another one, and nothing
  /// on the server shows whose it is.
  static const historyMissing = UsirError(
    kind: ErrorKind.notFound,
    code: 'USIR_SECURITY_KEY_HISTORY_MISSING',
    message: 'nothing shows whose key this is (mock core)',
  );
}

/// The mock of [Reauth], on fake data in memory: the second verification
/// before a sensitive operation, for the account on [phone]. WP3 adds a
/// fake here for every function that it gives the Rust object.
class MockReauth with MockOpaque implements Reauth {
  MockReauth(this._goOn, {required this.phone, this.asksForGuard = false});

  final FutureOr<void> Function() _goOn;

  /// The phone.
  final MockPhone phone;

  /// Whether the user also has to give the login passphrase.
  final bool asksForGuard;

  /// Where codes went, one for each.
  int codesSent = 0;

  /// Whether the user is verified, and the operation done.
  bool isVerified = false;

  MockCodeCheck? _code;
  MockServiceCheck? _service;
  bool _userVerified = false;

  /// The user is verified: goes on with the operation that asked for it,
  /// as the core library does.
  Future<void> verified() async {
    if (isVerified) return;
    _userVerified = true;
    await _goOn();
    isVerified = true;
  }

  @override
  LoginIdentity identity() => phone.loginIdentity!;

  @override
  Future<CodeSent> sendCode() async {
    if (identity() case LoginIdentity_Email() || LoginIdentity_Phone()) {
      phone.throwServerError();
      _code = MockCodeCheck();
      codesSent++;
      return MockCodeCheck.sent;
    }
    throw MockErrors.invalidInput;
  }

  @override
  Future<void> verifyCode({required String code, String? loginGuard}) async {
    if (!_userVerified) {
      final sent = _code;
      if (sent == null) throw MockErrors.invalidInput;
      phone.throwServerError();
      sent.check(code);
      if (asksForGuard) phone.account?.checkGuard(loginGuard);
    }
    await verified();
  }

  @override
  Future<ServicePrompt> startService() async {
    final service = switch (identity()) {
      LoginIdentity_Google() => LoginService.google,
      LoginIdentity_Apple() => LoginService.apple,
      LoginIdentity_Email() ||
      LoginIdentity_Phone() ||
      LoginIdentity_Key() => throw MockErrors.invalidInput,
    };
    phone.throwServerError();
    return (_service = phone.serviceCheck = MockServiceCheck(service)).prompt;
  }

  @override
  Future<void> verifyWithService({String? idToken}) async {
    if (!_userVerified) {
      final service = _service;
      if (service == null) throw MockErrors.invalidInput;
      phone.throwServerError();
      if (service.take(idToken) != identity()) {
        throw MockLoginErrors.wrongAccount;
      }
    }
    await verified();
  }
}

/// A login with a code or at a login service that is under way.
class _OpenLogin {
  _OpenLogin.code(this.server, LoginIdentity to, this.inviteCode)
    : identity = to,
      code = MockCodeCheck(),
      service = null;

  _OpenLogin.service(this.server, MockServiceCheck this.service)
    : identity = null,
      code = null,
      inviteCode = null;

  final MockServer server;
  final LoginIdentity? identity;
  final MockCodeCheck? code;
  final MockServiceCheck? service;
  final String? inviteCode;

  /// When it began, or the code was sent.
  final DateTime since = clock.now();
}

/// The mock of [AuthApi], on fake data in memory. WP3 adds a fake here
/// for every function it gives the Rust object; those of key identities are
/// WP4's.
///
/// Whoever logs in is then on [phone], which also reaches the servers
/// ([MockPhone.servers]) and holds the keys that they know
/// ([MockPhone.serverKeys]). The code in every message is
/// [MockCodeCheck.code]; an identity token is the email address of the
/// Google or Apple account it is for.
class MockAuthApi with MockOpaque implements AuthApi {
  /// The phone; [MockUsirApp] puts its own here.
  MockPhone phone = MockPhone();

  /// Whether solving the puzzles of the servers waits for the test, which
  /// then ends the tasks in [humanChecks].
  bool holdHumanChecks = false;

  /// The puzzles solved so far, the latest last.
  final List<MockTaskHandle> humanChecks = [];

  /// Where codes went so far, the latest last.
  final List<LoginIdentity> codesSent = [];

  /// What [sendLoginCode] fails with, for example
  /// [MockLoginErrors.deliveryFailed].
  UsirError? codeError;

  /// The login services that have no page to log in on: only the system's
  /// component does.
  final Set<LoginService> servicesWithoutPage = {};

  /// Whether the account owns a community; [MockUsirApp] looks at its
  /// communities.
  bool Function() ownsCommunities = () => false;

  /// The key identity that waits on this phone ([MockPhone.waitingKey]).
  MockNewKey? get unregistered => phone.waitingKey;
  set unregistered(MockNewKey? key) => phone.waitingKey = key;

  /// What reading a stored key identity fails with:
  /// [MockSecurityErrors.keyIdentityUnreadable] or
  /// [MockSecurityErrors.keyIdentityNewer].
  UsirError? storedKeyError;

  final Map<(String, LoginMethod), MockTaskHandle> _solutions = {};
  _OpenLogin? _login;

  @override
  Future<ServerInfo> serverInfo({required String server}) async {
    final name = server.trim().toLowerCase();
    if (!_serverName.hasMatch(name)) throw MockErrors.invalidInput;
    final found = phone.server(name);
    return found == phone.ownServer
        ? found.info.value
        : found.infoWithoutAccount;
  }

  static final _serverName = RegExp(r'^[a-z0-9.:\[\]-]+$');

  @override
  Future<TaskHandle> prepareHumanCheck({
    required String server,
    required LoginMethod method,
  }) async {
    phone.server(server).requireMethod(method);
    return _humanCheck(server, method);
  }

  MockTaskHandle _humanCheck(String server, LoginMethod method) {
    final waiting = _solutions[(server, method)];
    if (waiting != null && !waiting.cancelRequested) return waiting;
    final task = _solutions[(server, method)] = MockTaskHandle();
    humanChecks.add(task);
    if (!holdHumanChecks) {
      scheduleMicrotask(() {
        task
          ..report(
            TaskProgress(
              done: BigInt.from(80),
              total: BigInt.from(100),
              stage: 'human_check',
            ),
          )
          ..finish();
      });
    }
    return task;
  }

  /// Waits for the solution of a puzzle and uses it up.
  Future<void> _useHumanCheck(String server, LoginMethod method) async {
    try {
      await _humanCheck(server, method).wait();
    } on UsirError {
      // The app cancelled it: the core library then solves one on its own.
    }
    _solutions.remove((server, method));
  }

  @override
  Future<CodeSent> sendLoginCode({
    required String server,
    required CodeAddress to,
    String? inviteCode,
  }) async {
    final address = _normalized(to);
    final found = phone.server(server)
      ..requireMethod(_methodOf(address))
      ..checkInviteCode(inviteCode);
    await _useHumanCheck(server, _methodOf(address));
    final error = codeError;
    if (error != null) throw error;
    codesSent.add(address);
    _login = _OpenLogin.code(found, address, inviteCode);
    return MockCodeCheck.sent;
  }

  /// The address as the servers compare it; throws when no code can go
  /// there.
  static LoginIdentity _normalized(CodeAddress to) {
    switch (to) {
      case CodeAddress_Email(:final address):
        final plain = address.trim().toLowerCase();
        if (RegExp(r'^[^\s@]+@[^\s@]+\.[^\s@]+$').hasMatch(plain)) {
          return LoginIdentity.email(address: plain);
        }
      case CodeAddress_Phone(:final number):
        final plain = number.replaceAll(RegExp(r'[\s()-]'), '');
        if (RegExp(r'^\+[1-9][0-9]{6,14}$').hasMatch(plain)) {
          return LoginIdentity.phone(number: plain);
        }
    }
    throw MockLoginErrors.addressInvalid;
  }

  static LoginMethod _methodOf(LoginIdentity identity) => switch (identity) {
    LoginIdentity_Email() => LoginMethod.email,
    LoginIdentity_Phone() => LoginMethod.phone,
    LoginIdentity_Google() => LoginMethod.google,
    LoginIdentity_Apple() => LoginMethod.apple,
    LoginIdentity_Key() => LoginMethod.key,
  };

  @override
  Future<LoginOutcome> logInWithCode({
    required String code,
    String? loginGuard,
  }) async {
    final login = _login;
    if (login == null || login.code == null) throw MockErrors.invalidInput;
    phone.throwServerError();
    login.code!.check(code);
    return _logIn(
      login.server,
      login.identity!,
      inviteCode: login.inviteCode,
      loginGuard: loginGuard,
      onlyOnce: true,
    );
  }

  /// Logs in to the account with [identity], or signs up. When a new
  /// account cannot sign up, a login that works [onlyOnce] is over.
  LoginOutcome _logIn(
    MockServer server,
    LoginIdentity identity, {
    String? inviteCode,
    String? loginGuard,
    bool onlyOnce = false,
  }) {
    final known = server.accounts[identity];
    if (known != null) {
      phone.checkExists(known.userId);
      known.checkGuard(loginGuard);
      phone.signIn(known.userId, identity: identity, recovery: known.recovery);
      phone
        ..recoverySecret ??= known.recoverySecret
        ..encryptionIdentity = known.encryptionIdentity;
      _login = null;
      return LoginOutcome.existingAccount;
    }
    // Whoever has to log in again gets no new account.
    if (phone.session.value.userId != null) throw MockLoginErrors.otherAccount;
    try {
      server.requireSignUp(_methodOf(identity), inviteCode);
    } on UsirError {
      if (onlyOnce) _login = null;
      rethrow;
    }
    phone.signIn(
      server.signUp(identity).userId,
      identity: identity,
      isNew: true,
    );
    _login = null;
    return LoginOutcome.newAccount;
  }

  @override
  Future<ServicePrompt> startServiceLogin({
    required String server,
    required LoginService service,
  }) async {
    final check = MockServiceCheck(
      service,
      hasPage: !servicesWithoutPage.contains(service),
    );
    final found = phone.server(server)
      ..requireMethod(_methodOf(check.identity(null)));
    _login = _OpenLogin.service(found, phone.serviceCheck = check);
    return check.prompt;
  }

  /// Starting the app once more on the same mock core stands for closing it
  /// in between: this is what it finds.
  @override
  Future<LoginUnderWay?> loginUnderWay() async {
    final login = _login;
    if (login == null) return null;
    final passed = clock.now().difference(login.since).inMilliseconds;
    final sent = MockCodeCheck.sent;
    if (passed >= sent.validMs) return null;
    if (login.service case final check?) {
      final url = check.prompt.url;
      if (url == null) return null;
      return LoginUnderWay.service(
        server: login.server.name,
        service: check.service,
        url: url,
      );
    }
    return LoginUnderWay.code(
      server: login.server.name,
      to: switch (login.identity!) {
        LoginIdentity_Phone(:final number) => CodeAddress.phone(number: number),
        LoginIdentity_Email(:final address) => CodeAddress.email(
          address: address,
        ),
        LoginIdentity_Google() ||
        LoginIdentity_Apple() ||
        LoginIdentity_Key() => throw StateError('no code goes there'),
      },
      inviteCode: login.inviteCode,
      sent: CodeSent(
        validMs: sent.validMs - passed,
        resendAfterMs: max(0, sent.resendAfterMs - passed),
      ),
    );
  }

  @override
  Future<LoginOutcome> logInWithService({
    String? idToken,
    String? inviteCode,
  }) async {
    final login = _login;
    if (login == null || login.service == null) throw MockErrors.invalidInput;
    final identity = login.service!.take(idToken);
    phone.throwServerError();
    login.server.checkInviteCode(inviteCode);
    await _useHumanCheck(login.server.name, _methodOf(identity));
    return _logIn(login.server, identity, inviteCode: inviteCode);
  }

  @override
  Future<LoginIdentity?> loginIdentity() async =>
      phone.keyWithoutArchive == null
      ? phone.loginIdentity
      : const LoginIdentity.key();

  @override
  Future<void> completeTakeover() async {
    phone.throwServerError();
    final now = phone.session.value;
    if (now.phase != SessionPhase.takeoverPending) {
      throw MockLoginErrors.takeoverNotFound;
    }
    phone.inUseElsewhere.remove(now.userId);
    phone.session.value = SessionState(
      phase: SessionPhase.signedIn,
      userId: now.userId,
    );
  }

  /// The reasons why there is most likely no account any more.
  static const _ended = {
    SessionReason.accountStopped,
    SessionReason.accountGone,
    SessionReason.accountDeleted,
  };

  @override
  Future<void> logOut({required bool keepMessages}) async {
    final now = phone.session.value;
    _login = null;
    phone.key = null;
    if (phone.security.value.keyReplacement == KeyReplacement.prepared) {
      // The one that was to replace it is deleted as well.
      phone.updateSecurity(keyReplacement: KeyReplacement.none);
    }
    if (now.phase == SessionPhase.takeoverPending) {
      phone.endSession(SessionReason.takeoverEnded, keepMessages: keepMessages);
    } else if (keepMessages && now.userId != null) {
      phone.endSession(switch (now.reason) {
        // Logging out does not bring it back.
        final reason? when _ended.contains(reason) => reason,
        _ => SessionReason.loggedOut,
      });
    } else {
      phone.removeAccount();
    }
  }

  @override
  Future<Reauth?> deleteAccount({required bool keepMessages}) async {
    final reason = phone.session.value.reason;
    if (reason == SessionReason.accountDeleted ||
        reason == SessionReason.accountGone) {
      // The answer to an earlier one got lost, and the phone has found out.
      await logOut(keepMessages: keepMessages);
      return null;
    }
    phone
      ..requireSession()
      ..throwServerError();
    void delete() {
      if (ownsCommunities()) throw MockLoginErrors.ownsCommunities;
      phone.deactivated.add(phone.session.value.userId!);
      phone.ownServer?.accounts.remove(phone.loginIdentity);
      if (keepMessages) {
        phone
          ..key = null
          ..endSession(SessionReason.accountDeleted);
      } else {
        phone.removeAccount();
      }
    }

    if (phone.key == null) return _reauth(delete, asksForGuard: true);
    delete();
    return null;
  }

  /// Whether the server is too old to say what it has about an account.
  bool givesNoOwnData = false;

  /// Whether [exportOwnData] waits for the test, which then ends the tasks in
  /// [ownDataExports].
  bool holdOwnData = false;

  /// The tasks of [exportOwnData] so far, the latest last.
  final List<MockTaskHandle> ownDataExports = [];

  @override
  Future<TaskHandle> exportOwnData({required String path}) async {
    final task = MockTaskHandle();
    ownDataExports.add(task);
    if (holdOwnData) return task;
    try {
      phone
        ..requireSession()
        ..throwServerError();
      if (givesNoOwnData) throw MockErrors.unsupported;
      task.finish();
    } on UsirError catch (error) {
      task.finish(error);
    }
    return task;
  }

  /// Whether [repairArchive] waits for the test, which then ends the tasks in
  /// [repairs].
  bool holdRepair = false;

  /// The tasks of [repairArchive] so far, the latest last.
  final List<MockTaskHandle> repairs = [];

  /// What [repairArchive] cannot save.
  ArchiveLosses? losses;

  /// Whether [repairArchive] loses something that the core library itself
  /// keeps, so that the user has to log in again.
  bool repairEndsLogin = false;

  /// What [repairArchive] fails with, for example [MockErrors.storageFull].
  UsirError? repairError;

  @override
  Stream<ArchiveState> archiveState() => phone.archive.stream();

  @override
  Future<TaskHandle> repairArchive() async {
    final task = MockTaskHandle();
    repairs.add(task);
    final session = phone.session.value;
    if (session.userId == null && !phone.archive.value.damaged) {
      task.finish(MockErrors.noSession);
      return task;
    }
    // Before whoever waits for the task hears that it is over.
    task
        .wait()
        .then((_) => phone.repair(lost: losses, endsLogin: repairEndsLogin))
        .ignore();
    if (!holdRepair) scheduleMicrotask(() => task.finish(repairError));
    return task;
  }

  @override
  Future<void> markLossesSeen() async {
    final now = phone.archive.value;
    if (now.lost != null) {
      phone.archive.value = ArchiveState(damaged: now.damaged);
    }
  }

  /// The second verifications the app was asked for so far, the latest
  /// last.
  final List<MockReauth> reauths = [];

  MockReauth _reauth(void Function() goOn, {bool asksForGuard = false}) {
    final reauth = MockReauth(goOn, phone: phone, asksForGuard: asksForGuard);
    reauths.add(reauth);
    return reauth;
  }

  @override
  Future<LoginGuard> loginGuard() async {
    phone
      ..requireSession()
      ..throwServerError();
    final account = phone.account;
    return LoginGuard(
      available: _canHaveGuard,
      enabled: account?.loginGuard != null,
      setAtMs: account?.guardSetAtMs,
      wrongAttempts: account?.wrongGuards ?? 0,
      lastWrongAtMs: account?.lastWrongGuardAtMs,
    );
  }

  bool get _canHaveGuard => switch (phone.loginIdentity) {
    LoginIdentity_Email() || LoginIdentity_Phone() => true,
    _ => false,
  };

  @override
  Future<Reauth?> setLoginGuard({required String passphrase}) async {
    phone
      ..requireSession()
      ..throwServerError();
    if (!_canHaveGuard) throw MockLoginErrors.guardUnavailable;
    final plain = passphrase.trim();
    if (plain.runes.length < 8 ||
        plain.runes.toSet().length < 3 ||
        plain == '12345678') {
      throw MockLoginErrors.guardWeak;
    }
    final account = phone.account!;
    void set() {
      account
        ..loginGuard = plain
        ..guardSetAtMs = clock.now().millisecondsSinceEpoch
        ..wrongGuards = 0
        ..lastWrongGuardAtMs = null;
      phone.showNewPhone(null);
    }

    if (account.loginGuard != null) return _reauth(set);
    set();
    return null;
  }

  @override
  Future<Reauth?> removeLoginGuard() async {
    phone
      ..requireSession()
      ..throwServerError();
    final account = phone.account;
    if (account?.loginGuard == null) return null;
    return _reauth(
      () => account!
        ..loginGuard = null
        ..guardSetAtMs = null
        ..wrongGuards = 0
        ..lastWrongGuardAtMs = null,
    );
  }

  void _throwStoredKeyError() {
    final error = storedKeyError;
    if (error != null) throw error;
  }

  @override
  MnemonicCheck checkMnemonic({required String text}) =>
      MockMnemonics.check(text);

  @override
  List<String> completeMnemonicWord({required String prefix}) =>
      MockMnemonics.complete(prefix);

  @override
  Future<NewKey> createKeyIdentity({
    required String server,
    required MnemonicLanguage language,
  }) async {
    if (phone.session.value.phase != SessionPhase.signedOut ||
        !_serverName.hasMatch(server)) {
      throw MockErrors.invalidInput;
    }
    _throwStoredKeyError();
    if (unregistered != null) throw MockSecurityErrors.keyIdentityExists;
    final key = phone.freshKey();
    return unregistered = MockNewKey(
      phone: phone,
      userId: MockPhone.accountOf(key, server),
      key: key,
      language: language,
    );
  }

  @override
  Future<NewKey?> unregisteredKeyIdentity() async {
    if (phone.session.value.phase != SessionPhase.signedOut) return null;
    _throwStoredKeyError();
    return unregistered;
  }

  @override
  Future<void> discardKeyIdentity() async {
    if ((phone.key ?? phone.keyWithoutArchive) != null) {
      if (phone.session.value.isLoggedIn || storedKeyError == null) {
        throw MockSecurityErrors.keyIdentityInUse;
      }
    }
    if (storedKeyError == MockSecurityErrors.keyIdentityNewer) {
      throw MockSecurityErrors.keyIdentityNewer;
    }
    storedKeyError = null;
    unregistered = null;
    phone
      ..key = null
      ..keyWithoutArchive = null;
  }

  @override
  Future<void> registerKeyIdentity({String? inviteCode}) async {
    final waiting = await unregisteredKeyIdentity() as MockNewKey?;
    if (waiting == null) throw MockSecurityErrors.noKeyIdentity;
    if (!waiting.isBackedUp) throw MockSecurityErrors.backupUnchecked;
    final userId = waiting.userId();
    final server = MockPhone.serverOf(userId);
    if (waiting.isRegistered) {
      phone.signInWithKey(waiting.key, server);
      return;
    }
    phone.server(server).requireSignUp(LoginMethod.key, inviteCode);
    await _useHumanCheck(server, LoginMethod.key);
    phone.serverKeys[userId] = [waiting.key];
    phone.signIn(userId, key: waiting.key);
  }

  @override
  Future<void> logInAgainWithKey() async {
    final mayLogIn = switch (phone.session.value.reason) {
      SessionReason.logInAgain ||
      SessionReason.archiveDamaged ||
      SessionReason.archiveKeyMissing => true,
      _ => false,
    };
    final key = phone.key ?? phone.keyWithoutArchive;
    if (!mayLogIn || key == null) throw MockSecurityErrors.noKeyIdentity;
    _throwStoredKeyError();
    phone.signInWithKey(key, phone.serverWithKey(key));
  }

  @override
  Future<void> logInWithMnemonic({
    required String server,
    required String mnemonic,
  }) async {
    final key = MockMnemonics.keyOf(mnemonic);
    _throwStoredKeyError();
    phone.signInWithBackup(key, server);
  }
}
