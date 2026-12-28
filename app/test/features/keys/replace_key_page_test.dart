// SPDX-License-Identifier: AGPL-3.0-only

// A new key for a key identity: from what it does over its backup to where
// it is in place, and back into it wherever it stopped. Once the server has
// been told, the phone goes on without the user.

@TestOn('linux')
library;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_task.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/backup/export_backup_page.dart';
import 'package:usir_app/features/keys/key_backup_page.dart';
import 'package:usir_app/features/keys/key_words_page.dart';
import 'package:usir_app/features/keys/replace_key_page.dart';
import 'package:usir_app/features/security/account_and_backup_page.dart';
import 'package:usir_app/generated/usir_error_codes.g.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';

/// The key that the account has, and the one that comes in its place.
const _key = 5;
const _newKey = 7;

const _password = 'correct horse battery';

final _make = key('replaceKey.make');
final _open = key('replaceKey.open');
final _drop = key('replaceKey.drop');
final _go = key('replaceKey.go');
final _again = key('replaceKey.again');
final _done = key('replaceKey.done');

/// A key identity on this phone; with [state] it has begun to replace its
/// key, and has checked a backup of the new one if [isBackedUp]. The server
/// answers with [serverError], or, if [isHeld], when the test says so.
MockUsirApp _core({
  KeyReplacement state = KeyReplacement.none,
  bool isBackedUp = false,
  List<SecurityAlert> alerts = const [],
  UsirError? serverError,
  bool isHeld = false,
}) {
  final phone = MockPhone.keyIdentity(key: _key)..serverError = serverError;
  final core = MockUsirApp(phone: phone);
  core.securityApi.holdKeyReplacement = isHeld;
  phone.updateSecurity(keyReplacement: state, alerts: alerts);
  if (state != KeyReplacement.none) {
    core.securityApi.replacementKey = MockNewKey(
      phone: phone,
      userId: phone.session.value.userId!,
      key: _newKey,
      // Without a checked backup it does not get as far as the server.
      isBackedUp: isBackedUp || state == KeyReplacement.underWay,
    );
  }
  return core;
}

KeyReplacement _stateOf(MockUsirApp core) =>
    core.phone.security.value.keyReplacement;

/// Whether [text] stands somewhere on the page as a part of a text.
void _expectText(String text) => expect(find.textContaining(text), findsOne);

/// Opens the page from the one about the account on [core].
Future<MockSecurityApi> _start(WidgetTester tester, MockUsirApp core) async {
  await showCore(tester, core, const AccountAndBackupPage());
  await tapOn(tester, key('account.replaceKey'));
  expect(find.byType(ReplaceKeyPage), findsOneWidget);
  return core.securityApi;
}

/// Writes the 12 words down, and shows that with the right answers.
Future<void> _useWords(WidgetTester tester, MockSecurityApi security) async {
  await tapOn(tester, key('keys.words'));
  await tapOn(tester, key('keys.written'));
  final answer = security.replacementKey!.quizAnswer;
  for (final (index, word) in answer.indexed) {
    await typeInto(tester, key('keys.word.$index'), word);
  }
  await tapOn(tester, key('keys.check'));
}

void _report(MockTaskHandle task, String stage, [(int, int)? part]) =>
    task.report(
      TaskProgress(
        done: BigInt.from(part?.$1 ?? 0),
        total: part == null ? null : BigInt.from(part.$2),
        stage: stage,
      ),
    );

void _picture(
  String name,
  MockUsirApp Function() core, {
  Future<void> Function(WidgetTester tester, MockSecurityApi security)? act,
  Size size = phone,
}) {
  late MockUsirApp shown;
  pageGolden(
    name,
    size: size,
    core: () => shown = core(),
    page: () => const ReplaceKeyPage(),
    act: act == null ? null : (tester) => act(tester, shown.securityApi),
  );
}

void main() {
  setUpGoldens();

  _picture(
    'replace_key',
    () => _core(alerts: const [SecurityAlert.updateNeeded]),
    size: const Size(360, 1360),
  );

  _picture(
    'replace_key_backup',
    _core,
    act: (tester, _) => tapOn(tester, _make),
  );

  _picture('replace_key_waiting', () => _core(state: KeyReplacement.prepared));

  _picture(
    'replace_key_ready',
    () => _core(state: KeyReplacement.prepared, isBackedUp: true),
    act: (tester, _) => tapOn(tester, _open),
  );

  _picture(
    'replace_key_running',
    () => _core(state: KeyReplacement.underWay, isHeld: true),
    act: (tester, security) async {
      _report(security.keyReplacementTask!, 'messages', (2, 5));
      await settle(tester);
    },
  );

  _picture(
    'replace_key_offline',
    () =>
        _core(state: KeyReplacement.underWay, serverError: MockErrors.offline),
  );

  _picture(
    'replace_key_done',
    () => _core(alerts: const [SecurityAlert.keyReplaced]),
  );

  _picture(
    'replace_key_taken',
    () => _core(state: KeyReplacement.underWay, serverError: _conflict),
  );

  testWidgets('goes in place once its 12 words were checked', (tester) async {
    final core = _core();
    final security = await _start(tester, core);
    final system = systemOf(tester);
    // What the user has to know before.
    _expectText('原来的 12 个词和密钥文件都不能再登录');
    _expectText('拿到旧密钥的人要是抢先换了一把，账号就归他了');
    _expectText('他还能到那里注册出同样的身份');
    expect(find.text('先更新 App'), findsNothing);

    await tapOn(tester, _make);
    expect(system.ownerReasons, ['更换密钥']);
    expect(find.byType(KeyBackupPage), findsOneWidget);
    _expectText('原来的备份先别扔');
    expect(_stateOf(core), KeyReplacement.prepared);

    await _useWords(tester, security);
    expect(find.byType(KeyBackupPage), findsNothing);
    _expectText('备份没有问题');
    expect(core.phone.key, _key);

    final newKey = security.replacementKey!.key;
    await tapOn(tester, _go);
    expect(system.ownerReasons, ['更换密钥', '更换密钥']);
    expect(find.text('新的密钥换好了'), findsOneWidget);
    expect(find.text('销毁原来的备份'), findsOneWidget);
    expect(core.phone.key, newKey);
    expect(_stateOf(core), KeyReplacement.none);

    // The backup files of before do not bring the account back any more.
    await tapOn(tester, key('replaceKey.export'));
    expect(find.byType(ExportBackupPage), findsOneWidget);
    await goBack(tester);
    expect(core.phone.security.value.alerts, [SecurityAlert.keyReplaced]);
    await tapOn(tester, _done);
    expect(find.byType(ReplaceKeyPage), findsNothing);
    expect(find.byType(AccountAndBackupPage), findsOneWidget);
    expect(core.phone.security.value.alerts, isEmpty);
  });

  testWidgets('goes in place once its key file was checked', (tester) async {
    final core = _core();
    final security = await _start(tester, core);
    await tapOn(tester, _make);
    await tapOn(tester, key('keys.file'));
    await typeInto(tester, key('newPassword.typed'), _password);
    await typeInto(tester, key('newPassword.again'), _password);
    await tapOn(tester, key('keyFile.save'));
    await tapOn(tester, key('keyFile.pick'));
    await typeInto(tester, key('keyFile.password'), _password);
    await tapOn(tester, key('keyFile.check'));
    _expectText('备份没有问题');

    final newKey = security.replacementKey!.key;
    await tapOn(tester, _go);
    expect(core.phone.key, newKey);
  });

  testWidgets('the words come in another language with another key', (
    tester,
  ) async {
    final core = _core();
    final security = await _start(tester, core);
    await tapOn(tester, _make);
    final first = security.replacementKey!;
    expect(first.language, MnemonicLanguage.chineseSimplified);
    await tapOn(tester, key('keys.words'));
    await tapOn(tester, key('keys.language'));
    await tapOn(tester, agree);

    final second = security.replacementKey!;
    expect(second, isNot(same(first)));
    expect(second.language, MnemonicLanguage.english);
    expect(find.byType(KeyWordsPage), findsOneWidget);
    expect(find.text(MockMnemonics.words(second.key).first), findsOneWidget);
    expect(_stateOf(core), KeyReplacement.prepared);
  });

  testWidgets('nobody but the owner makes one or sees it', (tester) async {
    final core = _core();
    final security = await _start(tester, core);
    systemOf(tester).owner = OwnerCheck.closed;
    await tapOn(tester, _make);
    expect(security.replacementKey, isNull);

    final waiting = _core(state: KeyReplacement.prepared);
    await _start(tester, waiting);
    systemOf(tester).owner = OwnerCheck.closed;
    await tapOn(tester, _open);
    expect(find.byType(KeyBackupPage), findsNothing);

    final ready = _core(state: KeyReplacement.prepared, isBackedUp: true);
    final readySecurity = await _start(tester, ready);
    await tapOn(tester, _open);
    systemOf(tester).owner = OwnerCheck.closed;
    await tapOn(tester, _go);
    expect(readySecurity.keyReplacementTask, isNull);
  });

  testWidgets('waits when the user leaves before its backup is done', (
    tester,
  ) async {
    final core = _core();
    await _start(tester, core);
    await tapOn(tester, _make);
    await goBack(tester);
    expect(find.text('新的密钥还没有换上'), findsOneWidget);

    // They have shown a moment ago that the phone is theirs.
    await tapOn(tester, _open);
    expect(find.byType(KeyBackupPage), findsOneWidget);
    expect(systemOf(tester).ownerReasons, hasLength(1));
    await goBack(tester);

    await goBack(tester);
    expect(find.text('还没换上'), findsOneWidget);
    await tapOn(tester, key('account.replaceKey'));
    await tapOn(tester, _open);
    expect(systemOf(tester).ownerReasons, hasLength(2));
    expect(find.byType(KeyBackupPage), findsOneWidget);
  });

  testWidgets('needs no other backup than the one checked before', (
    tester,
  ) async {
    final core = _core(state: KeyReplacement.prepared, isBackedUp: true);
    await _start(tester, core);
    await tapOn(tester, _open);
    expect(find.byType(KeyBackupPage), findsNothing);
    await tapOn(tester, _go);
    expect(core.phone.key, _newKey);
  });

  testWidgets('can be dropped, and the old one stays', (tester) async {
    final core = _core(state: KeyReplacement.prepared);
    final security = await _start(tester, core);
    await tapOn(tester, _drop);
    _expectText('请把那份备份销毁');
    await tapOn(tester, refuse);
    expect(security.replacementKey, isNotNull);

    await tapOn(tester, _drop);
    await tapOn(tester, agree);
    expect(security.replacementKey, isNull);
    expect(_stateOf(core), KeyReplacement.none);
    expect(core.phone.key, _key);
    expect(find.byType(ReplaceKeyPage), findsNothing);
    expect(find.text('没有换，还是原来的密钥'), findsOneWidget);
  });

  testWidgets('says how far it is, and goes on without the user', (
    tester,
  ) async {
    final core = _core(
      state: KeyReplacement.prepared,
      isBackedUp: true,
      isHeld: true,
    );
    final security = await _start(tester, core);
    await tapOn(tester, _open);
    await tapOn(tester, _go);
    final task = security.keyReplacementTask!;
    expect(find.text('正在告诉服务器'), findsOneWidget);
    for (final (stage, text) in [
      ('submit', '正在告诉服务器'),
      ('identity', '正在重新设置加密'),
      ('messages', '正在把以前的消息转到新的密钥下'),
    ]) {
      _report(task, stage);
      await settle(tester);
      expect(find.text(text), findsOneWidget);
    }
    _expectText('可以离开这一页');
    expect(_drop, findsNothing);

    await goBack(tester);
    expect(find.text('正在换'), findsOneWidget);
    expect(key('banner.keyReplacement'), findsOneWidget);
    task.finish();
    await settle(tester);
    expect(core.phone.key, _newKey);
    expect(key('banner.keyReplacement'), findsNothing);
    await tapOn(tester, key('alert.keyReplaced'));
    expect(find.text('销毁原来的备份'), findsOneWidget);
    await tapOn(tester, _done);
    expect(key('alert.keyReplaced'), findsNothing);
  });

  testWidgets('is at it at once when the user comes back', (tester) async {
    final core = _core(state: KeyReplacement.underWay, isHeld: true);
    final security = await _start(tester, core);
    // The user has shown that the phone is theirs when it began.
    expect(systemOf(tester).ownerReasons, isEmpty);
    expect(find.text('正在告诉服务器'), findsOneWidget);
    security.keyReplacementTask!.finish();
    await settle(tester);
    expect(find.text('新的密钥换好了'), findsOneWidget);
    expect(core.phone.key, _newKey);
  });

  testWidgets('goes on after the network was gone', (tester) async {
    final core = _core(state: KeyReplacement.prepared, isBackedUp: true);
    await _start(tester, core);
    await tapOn(tester, _open);
    core.phone.serverError = MockErrors.offline;
    await tapOn(tester, _go);
    expect(find.text('正在换密钥'), findsOneWidget);
    _expectText('连不上服务器');
    await tapOn(tester, _again);
    _expectText('连不上服务器');

    core.phone.serverError = null;
    await tapOn(tester, _again);
    expect(find.text('新的密钥换好了'), findsOneWidget);

    // Or the phone gets there by itself.
    final other = _core(
      state: KeyReplacement.underWay,
      serverError: MockErrors.offline,
    );
    await _start(tester, other);
    _expectText('连不上服务器');
    other.securityApi.goOnReplacingKey();
    await settle(tester);
    expect(find.text('新的密钥换好了'), findsOneWidget);
  });

  testWidgets('says what helps when the phone has lost the new key', (
    tester,
  ) async {
    // The server has not heard of it.
    final core = _core(state: KeyReplacement.prepared);
    final security = await _start(tester, core);
    security.newKeyIsLost = true;
    await tapOn(tester, _open);
    _expectText('点“不换了”，再重新生成一把');
    await tapOn(tester, _drop);
    await tapOn(tester, agree);
    expect(_stateOf(core), KeyReplacement.none);

    // It was there when the user came, but not when it was to go.
    final ready = _core(state: KeyReplacement.prepared, isBackedUp: true);
    final readySecurity = await _start(tester, ready);
    await tapOn(tester, _open);
    readySecurity.newKeyIsLost = true;
    await tapOn(tester, _go);
    _expectText('点“不换了”，再重新生成一把');

    // The server may have it.
    final underWay = _core(state: KeyReplacement.underWay);
    underWay.securityApi.newKeyIsLost = true;
    await _start(tester, underWay);
    _expectText('请退出登录，再用新的备份登录');
    expect(_drop, findsNothing);
  });

  testWidgets('says that the account is gone when somebody was faster', (
    tester,
  ) async {
    for (final error in [_conflict, _superseded]) {
      final core = _core(state: KeyReplacement.prepared, isBackedUp: true);
      await _start(tester, core);
      await tapOn(tester, _open);
      core.phone.serverError = error;
      await tapOn(tester, _go);
      expect(find.text('有人抢先换了密钥'), findsOneWidget);
      _expectText('谁也收不回来');
      _expectText('在这台手机上退出登录');
      await tapOn(tester, key('replaceKey.export'));
      expect(find.byType(ExportBackupPage), findsOneWidget);
      await goBack(tester);
      await tapOn(tester, _done);
      expect(find.byType(ReplaceKeyPage), findsNothing);
    }
  });

  testWidgets('says that the app should be updated first', (tester) async {
    final core = _core(alerts: const [SecurityAlert.updateNeeded]);
    await _start(tester, core);
    expect(find.text('先更新 App'), findsOneWidget);
    // It is up to the user.
    await tapOn(tester, _make);
    expect(find.byType(KeyBackupPage), findsOneWidget);
  });

  testWidgets('says when the server takes no more new keys', (tester) async {
    final phone = MockPhone.keyIdentity(key: _key);
    await _start(tester, MockUsirApp(phone: phone, security: _FullChain()));
    await tapOn(tester, _make);
    _expectText('已经换过 64 次密钥');
    expect(find.byType(KeyBackupPage), findsNothing);
  });
}

const _conflict = UsirError(
  kind: ErrorKind.conflict,
  code: UsirErrorCodes.authKeyRotationConflict,
  message: 'the key was replaced by another one (mock core)',
);

/// The server took the new key, which somebody else has replaced since.
const _superseded = UsirError(
  kind: ErrorKind.unauthorized,
  code: UsirErrorCodes.authKeySuperseded,
  message: 'the new key was replaced as well (mock core)',
);

/// The account has had as many keys as there can be.
class _FullChain extends MockSecurityApi {
  @override
  Future<NewKey> prepareKeyReplacement({required MnemonicLanguage language}) =>
      Future.error(
        const UsirError(
          kind: ErrorKind.conflict,
          code: UsirErrorCodes.authKeyChainFull,
          message: 'the key was replaced 64 times (mock core)',
        ),
      );
}
