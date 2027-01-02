// SPDX-License-Identifier: AGPL-3.0-only

// AuthApi, SettingsApi and what they need of UsirApp, against the core
// library built for this machine (`cargo build -p usir-ffi` in core/ first),
// without a server: logging in to one has its tests in core/usir-ffi/ and
// core/usir-core/. A function with a stream never fails: an error it
// returned would reach no listener and surface as an error nobody can catch.
// Key identities are in security_test.dart.
@Tags(['host-core'])
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';

import '../support/core_harness.dart';

const _wait = Duration(seconds: 10);
const _server = 'usir.test';

/// No name below `.invalid` is ever found (RFC 6761).
const _nobody = 'nobody.invalid';

/// Runs [body] and gives the errors that nobody caught while it ran or
/// shortly after, its own included.
Future<List<Object>> _uncaughtErrors(Future<void> Function() body) {
  final errors = <Object>[];
  final finished = Completer<List<Object>>();
  runZonedGuarded(() async {
    try {
      await body();
    } catch (error) {
      errors.add(error);
    }
    // A function's error arrives after its stream ended.
    await Future<void>.delayed(const Duration(milliseconds: 300));
    finished.complete(errors);
  }, (error, _) => errors.add(error));
  return finished.future;
}

Matcher _fails(ErrorKind kind, [String? code]) => throwsA(
  isA<UsirError>()
      .having((e) => e.kind, 'kind', kind)
      .having((e) => e.code, 'code', code ?? anything),
);

void main() {
  setUpAll(loadHostCore);

  late Directory dir;
  late UsirApp core;

  /// Starts the app that has its files in [dir].
  Future<UsirApp> open() async {
    final core = await UsirApp.open(
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh-Hans'),
      host: HostServices(
        dataDir: dir.path,
        cacheDir: dir.path,
        foreground: true,
        network: NetworkKind.unknown,
      ),
    );
    addTearDown(core.dispose);
    return core;
  }

  setUp(() async {
    dir = await Directory.systemTemp.createTemp('usir-host-core-');
    addTearDown(() => dir.delete(recursive: true));
    core = await open();
  });

  test('the streams start with what is known without an account', () async {
    SessionState? session;
    Connection? connection;
    Settings? settings;
    OwnProfile? profile;
    ServerInfo? server;
    final errors = await _uncaughtErrors(() async {
      session = await core.sessionState().first.timeout(_wait);
      connection = await core.connection().first.timeout(_wait);
      settings = await core.settings().settings().first.timeout(_wait);
      profile = await core.settings().ownProfile().first.timeout(_wait);
      server = await core.settings().server().first.timeout(_wait);
    });
    expect(errors, isEmpty);
    expect(session, const SessionState(phase: SessionPhase.signedOut));
    expect(connection, Connection.idle);
    // The mock begins with the same settings.
    expect(settings, MockSettingsApi.defaults);
    expect(profile, isNull);
    expect(server, isNull);
  });

  test('without an account there is nothing to end', () async {
    final auth = core.auth();
    expect(await auth.loginIdentity(), isNull);
    expect(await auth.loginUnderWay(), isNull);
    await expectLater(
      auth.completeTakeover(),
      _fails(ErrorKind.notFound, 'USIR_AUTH_TAKEOVER_NOT_FOUND'),
    );
    await auth.logOut(keepMessages: true);
    await auth.logOut(keepMessages: false);
    expect(
      await core.sessionState().first.timeout(_wait),
      const SessionState(phase: SessionPhase.signedOut),
    );
  });

  test('without an account there is no archive to repair', () async {
    final auth = core.auth();
    const whole = ArchiveState(damaged: false);
    expect(await auth.archiveState().first.timeout(_wait), whole);
    final repair = await auth.repairArchive();
    await expectLater(
      repair.wait().timeout(_wait),
      _fails(ErrorKind.unauthorized, 'USIR_CLIENT_NO_SESSION'),
    );
    await auth.markLossesSeen();
    expect(await auth.archiveState().first.timeout(_wait), whole);
  });

  test('a login that cannot be is refused before a server is asked', () async {
    final auth = core.auth();
    for (final server in ['', 'https://$_server/', 'a b']) {
      await expectLater(
        auth.serverInfo(server: server),
        _fails(ErrorKind.invalidInput, 'USIR_CLIENT_INVALID_INPUT'),
      );
    }
    for (final to in const [
      CodeAddress.email(address: 'me'),
      CodeAddress.phone(number: '13800138000'),
    ]) {
      await expectLater(
        auth.sendLoginCode(server: _server, to: to),
        _fails(ErrorKind.invalidInput, 'USIR_LOGIN_ADDRESS_INVALID'),
      );
    }
    for (final call in <Future<Object?> Function()>[
      () => auth.logInWithCode(code: '000000'),
      () => auth.logInWithService(idToken: 'a.b.c'),
      auth.logInWithService,
    ]) {
      await expectLater(
        call(),
        _fails(ErrorKind.invalidInput, 'USIR_CLIENT_INVALID_INPUT'),
      );
    }
  });

  test('a server that nobody finds is no server', () async {
    final auth = core.auth();
    for (final call in <Future<Object?> Function()>[
      () => auth.serverInfo(server: _nobody),
      () => auth.prepareHumanCheck(server: _nobody, method: LoginMethod.email),
      () => auth.sendLoginCode(
        server: _nobody,
        to: const CodeAddress.email(address: 'me@example.org'),
      ),
      () =>
          auth.startServiceLogin(server: _nobody, service: LoginService.google),
    ]) {
      await expectLater(
        call().timeout(_wait),
        _fails(ErrorKind.network, 'USIR_CLIENT_NETWORK'),
      );
    }
  });

  test('the settings of the phone stay without an account', () async {
    const both = Settings(
      neverServer: false,
      hideIp: false,
      acceptNudges: true,
      requestsFromCommunities: true,
      notificationContent: NotificationContent.nameOnly,
      language: AppLanguage.english,
      appLock: true,
    );
    final settings = core.settings();
    final shown = expectLater(
      settings.settings().timeout(_wait),
      emitsThrough(both),
    );
    await settings.setLanguage(value: AppLanguage.english);
    await settings.setAppLock(value: true);
    await shown;
    // The app starts again.
    final again = await open();
    expect(await again.settings().settings().first.timeout(_wait), both);
  });

  test('the settings and the pictures of an account need one', () async {
    final settings = core.settings();
    for (final call in <Future<void> Function()>[
      () => settings.setNeverServer(value: true),
      () => settings.setHideIp(value: true),
      () => settings.setAcceptNudges(value: false),
      () => settings.setRequestsFromCommunities(value: false),
      () => settings.setNotificationContent(
        value: NotificationContent.senderAndText,
      ),
      () => settings.markAnnouncementRead(announcementId: 'x', updatedAtMs: 1),
      () => settings.setName(name: 'x'),
      () => settings.setAvatar(path: 'x'),
      () => core.picture(uri: 'mxc://$_server/a', size: 64),
    ]) {
      await expectLater(
        call(),
        _fails(ErrorKind.unauthorized, 'USIR_CLIENT_NO_SESSION'),
      );
    }
  });

  test('deleting the account and its passphrase take a login', () async {
    final auth = core.auth();
    for (final call in <Future<Object?> Function()>[
      auth.loginGuard,
      () => auth.setLoginGuard(passphrase: 'correct horse'),
      auth.removeLoginGuard,
      () => auth.deleteAccount(keepMessages: false),
    ]) {
      await expectLater(
        call(),
        _fails(ErrorKind.unauthorized, 'USIR_CLIENT_NO_SESSION'),
      );
    }
  });

  test('the directory is asked through the server of the account', () async {
    final directory = core.directory();
    await expectLater(directory.categories(), _fails(ErrorKind.unauthorized));
    await expectLater(
      directory.search(query: const DirectoryQuery(text: 'chess')),
      _fails(ErrorKind.unauthorized),
    );
  });

  test('everything rests at once when the system asks for it', () async {
    core.setForeground(foreground: false);
    await core.restAtOnce().timeout(_wait);
    core.setForeground(foreground: true);
    expect(
      await core.sessionState().first.timeout(_wait),
      const SessionState(phase: SessionPhase.signedOut),
    );
  });

  test('without an account nothing takes up space', () async {
    final settings = core.settings();
    for (final call in <Future<Object?> Function()>[
      settings.storageUse,
      () async => (await settings.clearFiles(
        conversationIds: ['x'],
        pictures: true,
        files: true,
      )).wait(),
      () async => settings.clearCache(),
    ]) {
      await expectLater(
        call(),
        _fails(ErrorKind.unauthorized, 'USIR_CLIENT_NO_SESSION'),
      );
    }
  });
}
