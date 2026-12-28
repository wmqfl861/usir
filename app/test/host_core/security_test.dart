// SPDX-License-Identifier: AGPL-3.0-only

// SecurityApi, the key identities of AuthApi and links, against the core
// library built for this machine (`cargo build -p usir-ffi` in core/ first),
// without a server: signing up and in with a key has its tests in
// core/usir-ffi/ and core/usir-core/. What needs an account says so. A
// function with a stream never fails: an error it returned would reach no
// listener and surface as an error nobody can catch.
@Tags(['host-core'])
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';

import '../support/core_harness.dart';

const _wait = Duration(seconds: 10);
const _password = 'correct horse battery';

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

Matcher _fails(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

final _invalidInput = _fails(
  'USIR_CLIENT_INVALID_INPUT',
  ErrorKind.invalidInput,
);

void main() {
  setUpAll(loadHostCore);

  late UsirApp core;
  late Directory dir;
  Future<NewKey> create(String server) => core.auth().createKeyIdentity(
    server: server,
    language: MnemonicLanguage.english,
  );
  setUp(() async {
    dir = await Directory.systemTemp.createTemp('usir-host-core-');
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

  test('new passwords and recovery keys', () {
    final security = core.security();
    NewPasswordCheck check(String password) =>
        security.checkNewPassword(password: password);
    expect(check('correct horse battery'), NewPasswordCheck.fine);
    // Wide characters and spaces around it, as an input method types them.
    expect(check('　password-12　'), NewPasswordCheck.tooShort);
    expect(check('２０２６１２２３０９３０'), NewPasswordCheck.tooSimple);
    expect(check('٢٠٢٦١٢٢٣٠٩٣٠'), NewPasswordCheck.tooSimple);
    expect(check('abababababab'), NewPasswordCheck.tooSimple);

    final password = security.generatePassword();
    expect(password, matches(RegExp(r'^[a-z]{5}(-[a-z]{5}){3}$')));
    expect(check(password), NewPasswordCheck.fine);
    expect(security.generatePassword(), isNot(password));

    final key = security.generateRecoveryKey();
    expect(
      key,
      matches(
        RegExp(r'^Es[1-9A-HJ-NP-Za-km-z]{2}( [1-9A-HJ-NP-Za-km-z]{4}){11}$'),
      ),
    );
    expect(security.generateRecoveryKey(), isNot(key));
  });

  test('the other functions fail as the caller can catch', () async {
    final security = core.security();
    final nobody = _fails('USIR_CLIENT_NO_SESSION', ErrorKind.unauthorized);
    await expectLater(security.devices(), nobody);
    await expectLater(security.setRecovery(secret: _password), nobody);
    await expectLater(
      security.dismissAlert(alert: SecurityAlert.recoveryMissing),
      nobody,
    );
    await expectLater(security.startVerification(), nobody);
    await expectLater(security.acceptVerification(requestId: 'r'), nobody);
    await expectLater(security.declineVerification(requestId: 'r'), nobody);
    await expectLater(security.resetIdentity(secret: _password), nobody);
    await expectLater(
      security.contactIdentity(
        contact: const ContactRef.member(communityId: 'c', memberId: 'm'),
        link: 'usir://u#',
      ),
      nobody,
    );
    await expectLater(
      security.confirmContact(
        contact: const ContactRef.user(userId: '@ben:usir.test'),
        shown: 'x',
      ),
      nobody,
    );
    await expectLater(
      security.prepareKeyReplacement(language: MnemonicLanguage.english),
      nobody,
    );
    await expectLater(security.newKey(), nobody);
    await expectLater(security.discardNewKey(), nobody);
    await expectLater(security.replaceKey(), nobody);
  });

  test('the 12 words are read while the user types them', () {
    final auth = core.auth();
    (String, MnemonicProblem?) read(String text) {
      final check = auth.checkMnemonic(text: text);
      final words = [
        for (final word in check.words)
          word.known ? word.text : '?${word.text}',
      ];
      return (words.join(' '), check.problem);
    }

    expect(read(''), ('', MnemonicProblem.wordCount));
    expect(read('Legal winn'), ('legal ?winn', MnemonicProblem.wordCount));
    // The example of BIP-39 for sixteen bytes of 0x7f.
    const legal =
        'legal winner thank year wave sausage '
        'worth useful legal winner thank yellow';
    expect(read(legal), (legal, null));
    expect(
      read(legal.replaceFirst('yellow', 'year')).$2,
      MnemonicProblem.checksum,
    );
    expect(
      read(legal.replaceFirst('yellow', '山')).$2,
      MnemonicProblem.unknownWord,
    );

    List<String> complete(String prefix) =>
        auth.completeMnemonicWord(prefix: prefix);
    expect(complete('Abs'), ['absent', 'absorb', 'abstract', 'absurd']);
    expect(complete('a'), hasLength(8));
    expect(complete('山'), ['山']);
    expect(complete(''), isEmpty);
  });

  test('links do what belongs where they came in', () async {
    const user = '@ben:usir.test';
    final masterKey = 'A' * 43;
    final space = '!${'A' * 43}';
    Future<LinkTarget> open(String link, LinkEntry entry) =>
        core.openLink(link: link, entry: entry);

    // Nobody is logged in, so every server is another one.
    expect(
      await open('  usir://u#$user/$masterKey\n', const LinkEntry.paste()),
      const LinkTarget.user(
        userId: user,
        serverName: 'usir.test',
        askFirst: true,
      ),
    );
    expect(
      await open('usir://c#usir.test/$space', const LinkEntry.opened()),
      LinkTarget.community(
        communityId: 'usir.test/$space',
        serverName: 'usir.test',
        askFirst: true,
      ),
    );
    expect(
      await open('usir://c#usir.test/$space', const LinkEntry.migrationScan()),
      const LinkTarget.notHere(kind: LinkKind.community),
    );
    // No login waits for this answer.
    expect(
      await open(
        'usir://oidc#state=$masterKey&error=x',
        const LinkEntry.opened(),
      ),
      const LinkTarget.notHere(kind: LinkKind.loginCallback),
    );
    expect(
      await open('https://Example.org', const LinkEntry.scan()),
      const LinkTarget.web(url: 'https://example.org/', host: 'example.org'),
    );
    expect(
      await open('javascript:alert(1)', const LinkEntry.opened()),
      const LinkTarget.notHere(kind: LinkKind.other),
    );
    await expectLater(
      open('usir://u#', const LinkEntry.scan()),
      _fails('USIR_LINK_MALFORMED', ErrorKind.invalidInput),
    );
    await expectLater(
      open('usir://m#2/x', const LinkEntry.migrationScan()),
      _fails('USIR_LINK_NEWER_VERSION', ErrorKind.unsupported),
    );
    // Verifying somebody needs the account.
    await expectLater(
      open(
        'usir://u#$user/$masterKey',
        const LinkEntry.inPersonScan(
          contact: ContactRef.chat(chatId: 'chat-1'),
        ),
      ),
      _fails('USIR_CLIENT_NO_SESSION', ErrorKind.unauthorized),
    );
  });

  test('a key identity is made and backed up on the phone', () async {
    final auth = core.auth();
    final notFound = _fails('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound);
    expect(await auth.unregisteredKeyIdentity(), isNull);
    final none = _fails('USIR_SECURITY_NO_KEY_IDENTITY', ErrorKind.notFound);
    await expectLater(auth.registerKeyIdentity(), none);
    await expectLater(auth.logInAgainWithKey(), none);
    await expectLater(create('Usir.Test'), _invalidInput);

    final key = await create(_nobody);
    expect(key.userId(), matches(RegExp(r'^@k[a-z2-7]+:nobody\.invalid$')));
    expect(key.serverName(), _nobody);
    expect(key.registered(), isFalse);
    expect(await key.backedUp(), isFalse);
    final exists = _fails(
      'USIR_SECURITY_KEY_IDENTITY_EXISTS',
      ErrorKind.conflict,
    );
    await expectLater(create(_nobody), exists);
    await expectLater(
      auth.registerKeyIdentity(),
      _fails('USIR_SECURITY_BACKUP_UNCHECKED', ErrorKind.conflict),
    );

    final words = await key.words();
    expect(words, hasLength(12));
    final places = await key.quiz();
    expect(places, hasLength(3));
    expect(await key.answerQuiz(words: ['zoo', 'zoo', 'zoo']), isFalse);
    await expectLater(key.answerQuiz(words: ['zoo']), _invalidInput);
    final answer = [for (final place in await key.quiz()) words[place - 1]];
    expect(await key.answerQuiz(words: answer), isTrue);
    expect(await key.backedUp(), isTrue);
    await expectLater(key.words(), notFound);

    // The server is what is missing now, and the key waits for it.
    await expectLater(
      auth.registerKeyIdentity().timeout(_wait),
      _fails('USIR_CLIENT_NETWORK', ErrorKind.network),
    );
    final same = (await auth.unregisteredKeyIdentity())!;
    expect(same.userId(), key.userId());
    expect(await same.backedUp(), isTrue);
    await auth.discardKeyIdentity();
    await expectLater(key.backedUp(), notFound);
    expect(await auth.unregisteredKeyIdentity(), isNull);

    // Its words are those of no account, and reading them asks no server.
    await expectLater(
      auth.logInWithMnemonic(server: _nobody, mnemonic: 'zoo zoo'),
      _fails('USIR_SECURITY_MNEMONIC_WORD_COUNT', ErrorKind.invalidInput),
    );
    await expectLater(
      auth
          .logInWithMnemonic(server: _nobody, mnemonic: words.join(' '))
          .timeout(_wait),
      _fails('USIR_CLIENT_NETWORK', ErrorKind.network),
    );
  });

  test('a key file holds the key', () async {
    final key = await create(_nobody);
    final path = '${dir.path}/key.usir';
    await expectLater(
      key.saveKeyFile(path: path, password: '123456789012'),
      _fails('USIR_SECURITY_PASSWORD_WEAK', ErrorKind.invalidInput),
    );
    await key.saveKeyFile(path: path, password: _password);
    expect(await key.backedUp(), isFalse);
    final wrong = _fails('USIR_BACKUP_WRONG_PASSWORD', ErrorKind.invalidInput);
    await expectLater(
      key.checkKeyFile(path: path, password: 'correct horse butter'),
      wrong,
    );
    expect(await key.checkKeyFile(path: path, password: _password), isTrue);
    expect(await key.backedUp(), isTrue);

    final file = await core.backup().openBackup(
      path: path,
      password: _password,
    );
    final info = file.info();
    expect(info.userId, key.userId());
    expect(info.keyFile, isTrue);
    expect(info.origin, BackupOrigin.unknown);
    expect(info.canLogIn, isTrue);
    await expectLater(
      file.logIn().timeout(_wait),
      _fails('USIR_CLIENT_NETWORK', ErrorKind.network),
    );
  });
}
