// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';

import '../../generated/usir_constants.g.dart';
import '../../generated/usir_error_codes.g.dart';
import '../generated/api/auth.dart';
import '../generated/api/error.dart';
import '../generated/api/security.dart';
import 'mock_support.dart';

/// The errors of logging in, of the second verification and of the login
/// passphrase that the mocks throw besides those of every module
/// ([MockErrors]), as `core/usir-ffi/src/api/auth.rs` lists them.
abstract final class MockLoginErrors {
  /// Something answers at that name that the app cannot use.
  static const serverUnsupported = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_LOGIN_SERVER_UNSUPPORTED',
    message: 'this is not a U社 server (mock core)',
  );

  /// The server calls itself by another name.
  static const serverMismatch = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_LOGIN_SERVER_MISMATCH',
    message: 'the server has another name (mock core)',
  );

  /// Not an email address, or not a number that can get an SMS.
  static const addressInvalid = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_LOGIN_ADDRESS_INVALID',
    message: 'no code can go to this address (mock core)',
  );

  /// Google or Apple sent the user back without an answer.
  static const serviceFailed = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_LOGIN_SERVICE_FAILED',
    message: 'the login service gave no answer (mock core)',
  );

  /// The login was for another account than the one on this phone.
  static const otherAccount = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_LOGIN_OTHER_ACCOUNT',
    message: 'another account is on this phone (mock core)',
  );

  /// The server does not take this way of logging in or signing up.
  static const methodDisabled = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.authMethodDisabled,
    message: 'the server does not take this method (mock core)',
  );

  /// The server asks new accounts for an invite code.
  static const inviteCodeRequired = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.authInviteCodeRequired,
    message: 'this server asks for an invite code (mock core)',
  );

  /// The server does not take this invite code.
  static const inviteCodeInvalid = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.authInviteCodeInvalid,
    message: 'the server does not take this invite code (mock core)',
  );

  /// The account was deleted, or the operator closed it.
  static const deactivated = UsirError(
    kind: ErrorKind.forbidden,
    code: 'M_USER_DEACTIVATED',
    message: 'the account was deactivated (mock core)',
  );

  /// Too many codes to this address; the next one can go in 45 seconds.
  static final deliveryLimitExceeded = UsirError(
    kind: ErrorKind.rateLimited,
    code: UsirErrorCodes.authDeliveryLimitExceeded,
    message: 'too many codes (mock core)',
    retryAfterMs: BigInt.from(45000),
  );

  /// The code could not be sent.
  static const deliveryFailed = UsirError(
    kind: ErrorKind.unavailable,
    code: UsirErrorCodes.authDeliveryFailed,
    message: 'the code could not be sent (mock core)',
  );

  /// The code is wrong.
  static const codeInvalid = UsirError(
    kind: ErrorKind.invalidInput,
    code: UsirErrorCodes.authCodeInvalid,
    message: 'wrong code (mock core)',
  );

  /// The code is too old or was wrong too often.
  static const codeExpired = UsirError(
    kind: ErrorKind.invalidInput,
    code: UsirErrorCodes.authCodeExpired,
    message: 'the code can no longer be used (mock core)',
  );

  /// The account has a login passphrase.
  static const guardRequired = UsirError(
    kind: ErrorKind.unauthorized,
    code: UsirErrorCodes.authLoginGuardRequired,
    message: 'the account has a login passphrase (mock core)',
  );

  /// The login passphrase is wrong; it can be tried again in [wait].
  static UsirError guardInvalid(Duration wait) => UsirError(
    kind: ErrorKind.unauthorized,
    code: UsirErrorCodes.authLoginGuardInvalid,
    message: 'wrong login passphrase (mock core)',
    retryAfterMs: BigInt.from(wait.inMilliseconds),
  );

  /// The login passphrase is too weak.
  static const guardWeak = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'M_WEAK_PASSWORD',
    message: 'weak login passphrase (mock core)',
  );

  /// The account cannot have a login passphrase.
  static const guardUnavailable = UsirError(
    kind: ErrorKind.forbidden,
    code: 'M_FORBIDDEN',
    message: 'only for an email address or a phone number (mock core)',
  );

  /// The answer of Google or Apple is not for this login, or too old.
  static const serviceAnswerExpired = UsirError(
    kind: ErrorKind.unauthorized,
    code: UsirErrorCodes.authOidcNonceMismatch,
    message: 'the answer is not for this login (mock core)',
  );

  /// The Google or Apple account is not the one of this account.
  static const wrongAccount = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.authReauthWrongAccount,
    message: 'this is not the account to verify (mock core)',
  );

  /// The account still owns communities.
  static const ownsCommunities = UsirError(
    kind: ErrorKind.conflict,
    code: UsirErrorCodes.authOwnsCommunities,
    message: 'the account owns communities (mock core)',
  );

  /// The takeover is over.
  static const takeoverNotFound = UsirError(
    kind: ErrorKind.notFound,
    code: UsirErrorCodes.authTakeoverNotFound,
    message: 'no takeover is under way (mock core)',
  );
}

/// An account on a [MockServer] that logs in with an email address, a phone
/// number, a Google or an Apple account.
class MockAccount {
  MockAccount(
    this.userId, {
    this.recovery = RecoveryState.missing,
    this.recoverySecret,
    this.encryptionIdentity = 1,
    this.loginGuard,
    this.guardSetAtMs,
    this.wrongGuards = 0,
    this.lastWrongGuardAtMs,
  });

  /// The account.
  final String userId;

  /// What it has set up to get its keys back on a new phone.
  RecoveryState recovery;

  /// That recovery key or password, which the server does not know.
  String? recoverySecret;

  /// All that it has had, as in [MockPhone.knownSecrets]. A phone learns them
  /// with the present one.
  final Map<String, int> knownSecrets = {};

  /// Which encryption identity it has: another number once it was reset.
  int encryptionIdentity;

  /// Its login passphrase, if it has one.
  String? loginGuard;

  /// When that was set.
  int? guardSetAtMs;

  /// How often somebody gave a wrong one since the last right one.
  int wrongGuards;

  /// The last of those times.
  int? lastWrongGuardAtMs;

  /// Throws unless [given] is the login passphrase, or there is none.
  void checkGuard(String? given) {
    if (loginGuard == null) return;
    if (given == null) throw MockLoginErrors.guardRequired;
    if (given.trim() != loginGuard) {
      wrongGuards++;
      lastWrongGuardAtMs = clock.now().millisecondsSinceEpoch;
      // The first four have no wait, as on the real servers.
      throw MockLoginErrors.guardInvalid(
        Duration(minutes: wrongGuards < 5 ? 0 : 1),
      );
    }
    wrongGuards = 0;
    lastWrongGuardAtMs = null;
  }
}

/// A server that the mock core reaches: what it says about itself, and the
/// accounts on it except key identities, which are in `MockPhone.serverKeys`.
class MockServer {
  MockServer({
    String name = UsirConstants.officialServerName,
    List<LoginMethod> loginMethods = LoginMethod.values,
    List<LoginMethod>? signUpMethods,
    Set<String>? inviteCodes,
    ServerRetention retention = defaultRetention,
    ServerLimits limits = defaultLimits,
    bool relay = true,
    List<Announcement> announcements = const [],
    OperatorContact contact = noContact,
    Map<LoginIdentity, MockAccount>? accounts,
  }) : _inviteCodes = inviteCodes,
       accounts = accounts ?? {},
       info = MockValue(
         ServerInfo(
           serverName: name,
           version: '0.1.0',
           loginMethods: loginMethods,
           signUpMethods: signUpMethods ?? loginMethods,
           inviteCodeRequired: inviteCodes != null,
           retention: retention,
           limits: limits,
           relayAvailable: relay,
           relayMaxFileBytes: relay ? MockServer.relayMaxFileBytes : null,
           announcements: announcements,
           contact: contact,
         ),
       );

  /// How long the servers keep messages unless their operators change it.
  static const defaultRetention = ServerRetention(
    privateDays: 3,
    communityDaysDefault: 90,
    communityDaysMin: 7,
    communityDaysMax: 365,
  );

  /// What the servers allow unless their operators change it.
  static const defaultLimits = ServerLimits(
    ownedCommunities: 10,
    joinedCommunities: 200,
    members: 5000,
    channels: 30,
    fileBytes: 100 * 1024 * 1024,
  );

  /// The largest file that goes through a relay.
  static const relayMaxFileBytes = 200 * 1024 * 1024;

  /// What an operator who has not said how to reach them has written.
  static const noContact = OperatorContact();

  /// What it says about itself.
  final MockValue<ServerInfo> info;

  /// What everything it is asked fails with, for example
  /// [MockLoginErrors.serverUnsupported]; `null` lets it answer.
  UsirError? error;

  /// Its accounts, by how they log in.
  final Map<LoginIdentity, MockAccount> accounts;

  Set<String>? _inviteCodes;
  int _signedUp = 0;

  /// Its name.
  String get name => info.value.serverName;

  /// The invite codes that it takes; `null` when it asks for none.
  Set<String>? get inviteCodes => _inviteCodes;
  set inviteCodes(Set<String>? codes) {
    _inviteCodes = codes;
    update(inviteCodeRequired: codes != null);
  }

  /// Changes some of [info] and tells every listener.
  void update({
    List<LoginMethod>? loginMethods,
    List<LoginMethod>? signUpMethods,
    bool? inviteCodeRequired,
    bool? relay,
    List<Announcement>? announcements,
    OperatorContact? contact,
  }) => info.value = _with(
    loginMethods: loginMethods,
    signUpMethods: signUpMethods,
    inviteCodeRequired: inviteCodeRequired,
    relay: relay,
    announcements: announcements,
    contact: contact,
  );

  ServerInfo _with({
    List<LoginMethod>? loginMethods,
    List<LoginMethod>? signUpMethods,
    bool? inviteCodeRequired,
    bool? relay,
    List<Announcement>? announcements,
    OperatorContact? contact,
  }) {
    final now = info.value;
    return ServerInfo(
      serverName: now.serverName,
      version: now.version,
      loginMethods: loginMethods ?? now.loginMethods,
      signUpMethods: signUpMethods ?? now.signUpMethods,
      inviteCodeRequired: inviteCodeRequired ?? now.inviteCodeRequired,
      retention: now.retention,
      limits: now.limits,
      relayAvailable: relay ?? now.relayAvailable,
      relayMaxFileBytes: relay ?? now.relayAvailable ? relayMaxFileBytes : null,
      announcements: announcements ?? now.announcements,
      contact: contact ?? now.contact,
    );
  }

  /// [info] as a phone without an account here gets it: no announcement is
  /// new to it.
  ServerInfo get infoWithoutAccount => _with(announcements: _read((_) => true));

  /// The user has seen the announcements that [which] picks.
  void markRead(bool Function(Announcement announcement) which) =>
      update(announcements: _read(which));

  List<Announcement> _read(bool Function(Announcement announcement) which) => [
    for (final announcement in info.value.announcements)
      if (!which(announcement))
        announcement
      else
        Announcement(
          id: announcement.id,
          title: announcement.title,
          body: announcement.body,
          language: announcement.language,
          updatedAtMs: announcement.updatedAtMs,
          unread: false,
        ),
  ];

  /// Throws when nobody can log in here with [method].
  void requireMethod(LoginMethod method) {
    if (!info.value.loginMethods.contains(method)) {
      throw MockLoginErrors.methodDisabled;
    }
  }

  /// Throws unless a new account can sign up here with [method].
  void requireSignUp(LoginMethod method, String? inviteCode) {
    if (!info.value.signUpMethods.contains(method)) {
      throw MockLoginErrors.methodDisabled;
    }
    checkInviteCode(inviteCode, required: true);
  }

  /// Throws when [inviteCode] is one that the server does not take, or, if
  /// it is [required], when the server asks for one and there is none.
  void checkInviteCode(String? inviteCode, {bool required = false}) {
    final codes = _inviteCodes;
    if (codes == null || (inviteCode == null && !required)) return;
    if (inviteCode == null) throw MockLoginErrors.inviteCodeRequired;
    if (!codes.contains(inviteCode.trim())) {
      throw MockLoginErrors.inviteCodeInvalid;
    }
  }

  /// Makes a new account that logs in with [identity].
  MockAccount signUp(LoginIdentity identity) {
    final letter = String.fromCharCode(0x61 + _signedUp++);
    return accounts[identity] = MockAccount('@umocknewaccount$letter:$name');
  }
}

/// Codes of six digits, for logging in and for the second verification.
class MockCodeCheck {
  /// The code in every message that the mock core sends.
  static const code = '246810';

  /// What sending one answers.
  static const sent = CodeSent(validMs: 600000, resendAfterMs: 60000);

  /// How often a wrong code can be given.
  static const tries = 5;

  int _wrong = 0;

  /// Throws unless [given] is the code.
  void check(String given) {
    if (_wrong >= tries) throw MockLoginErrors.codeExpired;
    if (given == code) return;
    _wrong++;
    throw _wrong >= tries
        ? MockLoginErrors.codeExpired
        : MockLoginErrors.codeInvalid;
  }
}

/// A login at Google or Apple that the user has started.
class MockServiceCheck {
  MockServiceCheck(this.service, {this.hasPage = true});

  /// Where.
  final LoginService service;

  /// Whether the user can log in on a page of the service.
  final bool hasPage;

  /// What the app gets to start it.
  ServicePrompt get prompt => ServicePrompt(
    nonce: 'mock-nonce',
    url: hasPage ? 'https://login.example/${service.name}' : null,
  );

  /// The answer that came with a link, once it has.
  LoginIdentity? answer;

  /// The Google or Apple account with this email address.
  LoginIdentity identity(String? email) => switch (service) {
    LoginService.google => LoginIdentity.google(email: email),
    LoginService.apple => LoginIdentity.apple(email: email),
  };

  /// Who the user is there: by [idToken], which in the mock core is the
  /// email address of that account, or by the answer that came with a link.
  LoginIdentity take(String? idToken) {
    if (idToken != null) return identity(idToken);
    return answer ?? (throw MockErrors.invalidInput);
  }
}
