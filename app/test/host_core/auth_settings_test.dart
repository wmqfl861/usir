// SPDX-License-Identifier: AGPL-3.0-only

// AuthApi, SettingsApi and what they need of UsirApp, against the core
// library built for this machine (`cargo build -p usir-ffi` in core/ first).
// A function with a stream never fails: an error it returned would reach no
// listener and surface as an error nobody can catch. The other functions
// are not implemented yet and say so. Key identities are in
// security_test.dart.
@Tags(['host-core'])
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';

import '../support/core_harness.dart';

const _wait = Duration(seconds: 10);
const _server = 'usir.test';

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

final _throwsUnsupported = throwsA(
  isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.unsupported),
);

void main() {
  setUpAll(loadHostCore);

  late UsirApp core;
  setUp(() async {
    final dir = await Directory.systemTemp.createTemp('usir-host-core-');
    addTearDown(() => dir.delete(recursive: true));
    core = await UsirApp.open(
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh-Hans'),
      host: HostServices(
        dataDir: dir.path,
        cacheDir: dir.path,
        foreground: true,
        network: NetworkKind.unknown,
      ),
    );
    addTearDown(core.dispose);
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

  test('the other functions fail as the caller can catch', () async {
    final auth = core.auth();
    final settings = core.settings();
    for (final call in <Future<Object?> Function()>[
      () => core.picture(uri: 'mxc://$_server/a', size: 64),
      () => auth.serverInfo(server: _server),
      () => auth.prepareHumanCheck(server: _server, method: LoginMethod.email),
      () => auth.sendLoginCode(
        server: _server,
        to: const CodeAddress.email(address: 'me@example.org'),
      ),
      () => auth.logInWithCode(code: '000000'),
      () =>
          auth.startServiceLogin(server: _server, service: LoginService.google),
      () => auth.logInWithService(idToken: 'token'),
      auth.loginIdentity,
      () async => auth.completeTakeover(),
      () async => auth.logOut(keepMessages: false),
      () => auth.deleteAccount(keepMessages: false),
      auth.loginGuard,
      () => auth.setLoginGuard(passphrase: 'correct horse'),
      auth.removeLoginGuard,
      () async => auth.logInAgainWithKey(),
      () async => settings.setNeverServer(value: true),
      () async => settings.setHideIp(value: true),
      () async => settings.setAcceptNudges(value: false),
      () async => settings.setRequestsFromCommunities(value: false),
      () async =>
          settings.setNotificationContent(value: NotificationContent.nameOnly),
      () async => settings.setLanguage(value: AppLanguage.english),
      () async => settings.setAppLock(value: true),
      () async => settings.setName(name: 'x'),
      () async => settings.setAvatar(path: 'x'),
      () async =>
          settings.markAnnouncementRead(announcementId: 'x', updatedAtMs: 1),
      settings.storageUse,
      () => settings.clearFiles(
        conversationIds: ['x'],
        pictures: true,
        files: true,
      ),
      () async => settings.clearCache(),
    ]) {
      await expectLater(call(), _throwsUnsupported);
    }
  });
}
