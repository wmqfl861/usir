// SPDX-License-Identifier: AGPL-3.0-only

// The mock of AuthApi signs up and in with a key identity as
// core/usir-ffi/src/api/auth.rs documents: registering waits for a checked
// backup, the key stays on the phone until then, and logging in never
// registers.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

const _server = 'usir.test';
const _password = 'correct horse battery';

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

Future<NewKey> _create(
  MockUsirApp core, {
  MnemonicLanguage language = MnemonicLanguage.english,
}) => core.auth().createKeyIdentity(server: _server, language: language);

void main() {
  test('signs up with the 12 words: shown, asked for, registered', () async {
    final core = MockUsirApp();
    final key = await _create(core);
    expect(key.userId(), startsWith('@k'));
    expect(key.userId(), endsWith(':$_server'));
    expect(key.serverName(), _server);
    expect(key.registered(), isFalse);
    final words = await key.words();
    expect(words, hasLength(12));
    expect(await key.backedUp(), isFalse);

    // Not before a backup was checked.
    await expectLater(
      core.auth().registerKeyIdentity(),
      _throwsUsir('USIR_SECURITY_BACKUP_UNCHECKED', ErrorKind.conflict),
    );

    // A wrong answer: other words are asked for.
    final first = await key.quiz();
    expect(first, hasLength(3));
    expect(await key.quiz(), first);
    expect(
      await key.answerQuiz(words: [for (final _ in first) 'able']),
      isFalse,
    );
    final next = await key.quiz();
    expect(next, isNot(first));
    await expectLater(
      key.answerQuiz(words: ['able']),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    expect(
      await key.answerQuiz(
        words: [for (final i in next) ' ${words[i - 1].toUpperCase()} '],
      ),
      isTrue,
    );
    expect(await key.backedUp(), isTrue);
    // From now on nothing shows the words again.
    await expectLater(
      key.words(),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );

    await core.auth().registerKeyIdentity();
    expect(
      await core.sessionState().first,
      SessionState(phase: SessionPhase.signedIn, userId: key.userId()),
    );
    final security = await core.security().securityState().first;
    expect(security.keyIdentity, isTrue);
    expect(security.encryption, EncryptionState.ready);
    expect(security.recovery, RecoveryState.identityBackup);
    expect(await core.auth().unregisteredKeyIdentity(), isNull);
    await expectLater(
      core.auth().registerKeyIdentity(),
      _throwsUsir('USIR_SECURITY_NO_KEY_IDENTITY', ErrorKind.notFound),
    );
  });

  test('a checked key file is a backup too', () async {
    final core = MockUsirApp();
    final key = await _create(core);
    await expectLater(
      key.saveKeyFile(path: '/tmp/key', password: '123456789012'),
      _throwsUsir('USIR_SECURITY_PASSWORD_WEAK', ErrorKind.invalidInput),
    );
    await key.saveKeyFile(path: '/tmp/key', password: _password);
    expect(await key.backedUp(), isFalse);
    await expectLater(
      key.checkKeyFile(path: '/tmp/key', password: 'something else'),
      _throwsUsir('USIR_BACKUP_WRONG_PASSWORD', ErrorKind.invalidInput),
    );
    // The file of another key is no backup of this one.
    core.phone.writeKeyFile(
      '/tmp/other',
      _password,
      userId: MockPhone.accountOf(9, _server),
      key: 9,
    );
    expect(
      await key.checkKeyFile(path: '/tmp/other', password: _password),
      isFalse,
    );
    expect(await key.backedUp(), isFalse);
    expect(
      await key.checkKeyFile(path: '/tmp/key', password: _password),
      isTrue,
    );
    await core.auth().registerKeyIdentity();
    expect(core.session.value.userId, key.userId());
  });

  test('the new key waits until it is registered or dropped', () async {
    final core = MockUsirApp();
    final auth = core.auth();
    expect(await auth.unregisteredKeyIdentity(), isNull);
    final key = await _create(core);
    expect(await auth.unregisteredKeyIdentity(), same(key));
    final exists = _throwsUsir(
      'USIR_SECURITY_KEY_IDENTITY_EXISTS',
      ErrorKind.conflict,
    );
    await expectLater(_create(core), exists);
    await expectLater(
      auth.logInWithMnemonic(server: _server, mnemonic: MockMnemonics.text(5)),
      exists,
    );
    await auth.discardKeyIdentity();
    expect(await auth.unregisteredKeyIdentity(), isNull);
    await auth.discardKeyIdentity();

    await expectLater(
      auth.createKeyIdentity(
        server: 'Usir.Test',
        language: MnemonicLanguage.english,
      ),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
  });

  test(
    'the server may refuse to register, and it can be tried again',
    () async {
      final core = MockUsirApp();
      core.phone.servers[_server]!.inviteCodes = {'welcome'};
      final key = await _create(core) as MockNewKey;
      await key.answerQuiz(words: key.quizAnswer);
      await expectLater(
        core.auth().registerKeyIdentity(),
        _throwsUsir('USIR_AUTH_INVITE_CODE_REQUIRED', ErrorKind.forbidden),
      );
      await expectLater(
        core.auth().registerKeyIdentity(inviteCode: 'hello'),
        _throwsUsir('USIR_AUTH_INVITE_CODE_INVALID', ErrorKind.forbidden),
      );
      core.phone.serverError = MockErrors.offline;
      await expectLater(
        core.auth().registerKeyIdentity(inviteCode: 'welcome'),
        _throwsUsir('USIR_CLIENT_NETWORK', ErrorKind.network),
      );
      expect(core.session.value.phase, SessionPhase.signedOut);
      core.phone.serverError = null;
      await core.auth().registerKeyIdentity(inviteCode: 'welcome');
      expect(core.session.value.phase, SessionPhase.signedIn);
    },
  );

  test('the key stays when another phone keeps the account', () async {
    final userId = MockPhone.accountOf(3, _server);
    final core = MockUsirApp(
      phone: MockPhone(
        serverKeys: {
          userId: [3],
          MockPhone.accountOf(4, _server): [4],
        },
      )..inUseElsewhere.add(userId),
    );
    final auth = core.auth();
    Future<void> logIn(int key) => auth.logInWithMnemonic(
      server: _server,
      mnemonic: MockMnemonics.text(key),
    );
    await logIn(3);
    expect(await auth.unregisteredKeyIdentity(), isNull);
    core.phone.endSession(SessionReason.takeoverEnded);
    expect(core.session.value.phase, SessionPhase.signedOut);

    final key = (await auth.unregisteredKeyIdentity())!;
    expect(key.userId(), userId);
    expect(key.registered(), isTrue);
    expect(await key.backedUp(), isTrue);
    await expectLater(
      key.words(),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    final exists = _throwsUsir(
      'USIR_SECURITY_KEY_IDENTITY_EXISTS',
      ErrorKind.conflict,
    );
    await expectLater(_create(core), exists);
    await expectLater(logIn(4), exists);

    // The account is there: no puzzle, and no invite code.
    core.phone.servers[_server]!.inviteCodes = {'welcome'};
    await auth.registerKeyIdentity();
    expect(core.session.value.phase, SessionPhase.takeoverPending);
    expect(core.authApi.humanChecks, isEmpty);
    core.phone.endSession(SessionReason.takeoverEnded);
    await logIn(3);
    expect(core.session.value.phase, SessionPhase.takeoverPending);

    // Whoever gives it up has nothing left here.
    await auth.logOut(keepMessages: true);
    expect(await auth.unregisteredKeyIdentity(), isNull);
  });

  test('a later key of the account takes the place of the one here', () async {
    final userId = MockPhone.accountOf(3, _server);
    final core = MockUsirApp(
      phone: MockPhone(
        serverKeys: {
          userId: [3],
        },
      )..inUseElsewhere.add(userId),
    );
    final auth = core.auth();
    Future<void> logIn(int key) => auth.logInWithMnemonic(
      server: _server,
      mnemonic: MockMnemonics.text(key),
    );
    await logIn(3);
    core.phone.endSession(SessionReason.takeoverEnded);
    expect(await auth.unregisteredKeyIdentity(), isNotNull);

    // The user has replaced it on the other phone.
    core.phone.serverKeys[userId]!.add(4);
    await expectLater(
      auth.registerKeyIdentity(),
      _throwsUsir('USIR_AUTH_KEY_SUPERSEDED', ErrorKind.unauthorized),
    );
    await logIn(4);
    expect(core.session.value.userId, userId);
    expect(core.phone.key, 4);
    expect(await auth.unregisteredKeyIdentity(), isNull);
  });

  test('a stored key that cannot be read can only be dropped', () async {
    final core = MockUsirApp();
    core.authApi.storedKeyError = MockSecurityErrors.keyIdentityUnreadable;
    await expectLater(
      core.auth().unregisteredKeyIdentity(),
      _throwsUsir('USIR_SECURITY_KEY_IDENTITY_UNREADABLE', ErrorKind.internal),
    );
    await core.auth().discardKeyIdentity();
    expect(await core.auth().unregisteredKeyIdentity(), isNull);

    // One of a newer version of the app stays.
    core.authApi.storedKeyError = MockSecurityErrors.keyIdentityNewer;
    final newer = _throwsUsir(
      'USIR_SECURITY_KEY_IDENTITY_NEWER',
      ErrorKind.unsupported,
    );
    await expectLater(core.auth().discardKeyIdentity(), newer);
    await expectLater(core.auth().unregisteredKeyIdentity(), newer);
  });

  test('logs in with the words in either language', () async {
    final userId = MockPhone.accountOf(3, _server);
    for (final text in [
      MockMnemonics.text(3),
      '\n${MockMnemonics.text(3).toUpperCase()}  ',
      MockMnemonics.text(3, language: MnemonicLanguage.chineseSimplified),
      // Without spaces.
      MockMnemonics.words(
        3,
        language: MnemonicLanguage.chineseSimplified,
      ).join(),
    ]) {
      final core = MockUsirApp(
        phone: MockPhone(
          serverKeys: {
            userId: [3],
          },
        ),
      );
      await core.auth().logInWithMnemonic(server: _server, mnemonic: text);
      expect(core.session.value.userId, userId, reason: text);
      expect(core.session.value.phase, SessionPhase.signedIn);
      expect(core.phone.key, 3);
      await expectLater(
        core.auth().discardKeyIdentity(),
        _throwsUsir('USIR_SECURITY_KEY_IDENTITY_IN_USE', ErrorKind.conflict),
      );
    }
  });

  test('says why the words do not log in', () async {
    final rotated = MockPhone.accountOf(1, _server);
    final deleted = MockPhone.accountOf(4, _server);
    final core = MockUsirApp(
      phone: MockPhone(
        serverKeys: {
          rotated: [1, 2],
          deleted: [4],
          MockPhone.accountOf(6, 'other.test'): [6],
        },
      )..deactivated.add(deleted),
    );
    final swapped = MockMnemonics.words(2);
    swapped.insert(0, swapped.removeLast());
    for (final (text, code, kind) in [
      (
        'able about',
        'USIR_SECURITY_MNEMONIC_WORD_COUNT',
        ErrorKind.invalidInput,
      ),
      (
        MockMnemonics.text(2).replaceFirst('above', 'abuve'),
        'USIR_SECURITY_MNEMONIC_UNKNOWN_WORD',
        ErrorKind.invalidInput,
      ),
      (
        swapped.join(' '),
        'USIR_SECURITY_MNEMONIC_CHECKSUM',
        ErrorKind.invalidInput,
      ),
      // Never registered, or on another server.
      (
        MockMnemonics.text(5),
        'USIR_AUTH_KEY_NOT_REGISTERED',
        ErrorKind.notFound,
      ),
      (
        MockMnemonics.text(6),
        'USIR_AUTH_KEY_NOT_REGISTERED',
        ErrorKind.notFound,
      ),
      // The key before the present one.
      (
        MockMnemonics.text(1),
        'USIR_AUTH_KEY_SUPERSEDED',
        ErrorKind.unauthorized,
      ),
      (MockMnemonics.text(4), 'M_USER_DEACTIVATED', ErrorKind.forbidden),
    ]) {
      await expectLater(
        core.auth().logInWithMnemonic(server: _server, mnemonic: text),
        _throwsUsir(code, kind),
        reason: text,
      );
    }
    expect(core.session.value.phase, SessionPhase.signedOut);
    // The present key logs in to the account that began with another one.
    await core.auth().logInWithMnemonic(
      server: _server,
      mnemonic: MockMnemonics.text(2),
    );
    expect(core.session.value.userId, rotated);
  });

  test('an account in use on another phone is taken over', () async {
    final userId = MockPhone.accountOf(3, _server);
    final core = MockUsirApp(
      phone:
          MockPhone(
              serverKeys: {
                userId: [3],
              },
            )
            ..inUseElsewhere.add(userId)
            ..holdSetUp = true,
    );
    final states = <EncryptionState>[];
    final subscription = core.security().securityState().listen(
      (state) => states.add(state.encryption),
    );
    addTearDown(subscription.cancel);
    await core.auth().logInWithMnemonic(
      server: _server,
      mnemonic: MockMnemonics.text(3),
    );
    expect(core.session.value.phase, SessionPhase.takeoverPending);
    core.phone.updateSecurity(encryption: EncryptionState.ready);
    await pumpEventQueue();
    // The core library fetches the account's other keys on its own.
    expect(states, [
      EncryptionState.unknown,
      EncryptionState.settingUp,
      EncryptionState.ready,
    ]);
  });

  test('checks the words while they are typed, and completes them', () {
    final auth = MockUsirApp().auth();
    MnemonicCheck check(String text) => auth.checkMnemonic(text: text);

    expect(check('').words, isEmpty);
    expect(check('').problem, MnemonicProblem.wordCount);
    final typing = check(' Able  about abov');
    expect(typing.words.map((w) => (w.text, w.known)), [
      ('able', true),
      ('about', true),
      ('abov', false),
    ]);
    expect(typing.problem, MnemonicProblem.wordCount);
    expect(check(MockMnemonics.text(20)).problem, isNull);
    // From both lists: those of the other one are marked.
    final mixed = check('${MockMnemonics.words(0).take(11).join(' ')} 山');
    expect(mixed.problem, MnemonicProblem.unknownWord);
    expect(mixed.words.last.known, isFalse);
    // The list is that of most of the words, not of the first one.
    expect(check('abov 山 水').words.map((w) => w.known), [false, true, true]);
    final repeated = check(List.filled(12, 'able').join(' '));
    expect(repeated.problem, MnemonicProblem.checksum);

    List<String> complete(String prefix) =>
        auth.completeMnemonicWord(prefix: prefix);
    expect(complete(''), isEmpty);
    expect(complete('Ab'), ['able', 'about', 'above']);
    expect(complete('able'), ['able']);
    expect(complete('山'), ['山']);
    expect(complete('zz'), isEmpty);
  });
}
