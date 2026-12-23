// SPDX-License-Identifier: AGPL-3.0-only

// SecurityApi, and the key identities of AuthApi, against the core library
// built for this machine (`cargo build -p usir-ffi` in core/ first). A
// function with a stream never fails: an error it returned would reach no
// listener and surface as an error nobody can catch. The other functions
// are not implemented yet and say so.
@Tags(['host-core'])
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';

import '../support/core_harness.dart';

const _wait = Duration(seconds: 10);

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
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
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
    SecurityState? state;
    OwnLink? link;
    List<VerificationRequest>? requests;
    final errors = await _uncaughtErrors(() async {
      final security = core.security();
      state = await security.securityState().first.timeout(_wait);
      link = await security.ownLink().first.timeout(_wait);
      requests = await security.verificationRequests().first.timeout(_wait);
    });
    expect(errors, isEmpty);
    expect(state!.keyIdentity, isFalse);
    expect(state!.encryption, EncryptionState.unknown);
    expect(state!.recovery, RecoveryState.unknown);
    expect(state!.keyReplacement, KeyReplacement.none);
    expect(state!.alerts, isEmpty);
    expect(link, const OwnLink(showQrCode: false));
    expect(requests, isEmpty);
  });

  test('the other functions fail as the caller can catch', () async {
    final security = core.security();
    // The ones that answer at once throw at once.
    expect(
      () => security.checkNewPassword(password: 'correct horse battery'),
      _throwsUnsupported,
    );
    await expectLater(security.devices(), _throwsUnsupported);
    await expectLater(security.resetIdentity(), _throwsUnsupported);
    await expectLater(
      security.contactIdentity(
        contact: const ContactRef.member(communityId: 'c', memberId: 'm'),
        link: 'usir://u#',
      ),
      _throwsUnsupported,
    );
    await expectLater(security.replaceKey(), _throwsUnsupported);
  });

  test('key identities and links fail as the caller can catch', () async {
    final auth = core.auth();
    expect(() => auth.checkMnemonic(text: 'able'), _throwsUnsupported);
    await expectLater(
      auth.createKeyIdentity(
        server: 'usir.test',
        language: MnemonicLanguage.english,
      ),
      _throwsUnsupported,
    );
    await expectLater(auth.registerKeyIdentity(), _throwsUnsupported);
    await expectLater(
      core.openLink(
        link: 'usir://u#',
        entry: const LinkEntry.inPersonScan(
          contact: ContactRef.chat(chatId: 'chat-1'),
        ),
      ),
      _throwsUnsupported,
    );
  });
}
