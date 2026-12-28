// SPDX-License-Identifier: AGPL-3.0-only

// The page about another phone that is logging in to the account.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/code_reauth_page.dart';
import 'package:usir_app/features/account/read_only_page.dart';
import 'package:usir_app/features/account/service_reauth_page.dart';
import 'package:usir_app/features/keys/replace_key_page.dart';
import 'package:usir_app/features/security/new_phone_page.dart';
import 'package:usir_app/features/security/set_login_guard_page.dart';
import 'package:usir_app/shell/all_sent.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

const _other = NewPhone(deviceId: 'NEW', name: 'Galaxy S26');

const _phoneNumber = LoginIdentity.phone(number: '+8613800138000');
const _google = LoginIdentity.google(email: 'me@example.org');
const _apple = LoginIdentity.apple(email: 'me@example.org');

const _passphrase = 'four unrelated words';

/// An account that logs in with [login], or a key identity, to which
/// [newPhone] is logging in. It has the login passphrase [guard], if any.
MockUsirApp _core({
  LoginIdentity login = MockPhone.defaultIdentity,
  bool isKeyIdentity = false,
  String? guard,
  NewPhone? newPhone = _other,
}) {
  final phone = isKeyIdentity
      ? MockPhone.keyIdentity(key: 1)
      : MockPhone.regular(loginIdentity: login);
  if (guard != null) phone.account!.loginGuard = guard;
  phone.showNewPhone(newPhone);
  return MockUsirApp(
    phone: phone,
    security: MockSecurityApi(
      devices: const [
        AccountDevice(
          deviceId: 'HERE',
          thisPhone: true,
          takingOver: false,
          verified: true,
        ),
        AccountDevice(
          deviceId: 'NEW',
          name: 'Galaxy S26',
          thisPhone: false,
          takingOver: true,
          verified: false,
        ),
      ],
    ),
  );
}

List<String> _devices(MockUsirApp core) => [
  for (final device in core.securityApi.deviceList) device.deviceId,
];

/// Whether [text] stands somewhere on the page as a part of a text.
void _expectText(String text) => expect(find.textContaining(text), findsOne);

final _guard = key('newPhone.guard');
final _remove = key('newPhone.remove');
final _over = find.text('那台手机不再登录了');

/// Opens the page the way there is: from the strip above the others.
Future<void> _open(WidgetTester tester) => tapOn(tester, key('newPhone.strip'));

/// Starts the app on [core] and opens the page.
Future<FakeSystem> _start(WidgetTester tester, MockUsirApp core) async {
  final system = FakeSystem(core);
  await withClock(Clock.fixed(pictureTime), () async {
    await tester.pumpWidget(
      UsirShell(
        // A new state every time.
        key: UniqueKey(),
        core: core,
        system: system,
        locale: const Locale('zh'),
        home: const Text('below'),
      ),
    );
    await settle(tester);
    await _open(tester);
  });
  return system;
}

void _picture(
  String name,
  MockUsirApp Function() core, {
  void Function(MockUsirApp core)? then,
}) {
  late MockUsirApp shown;
  pageGolden(
    name,
    opened: false,
    core: () => shown = core(),
    page: () => const SizedBox.shrink(),
    act: (tester) async {
      await _open(tester);
      then?.call(shown);
    },
  );
}

void main() {
  setUpGoldens();

  _picture('new_phone', _core);

  _picture(
    'new_phone_guarded',
    () => _core(login: _phoneNumber, guard: _passphrase),
  );

  _picture('new_phone_key', () => _core(isKeyIdentity: true));

  pageGolden(
    'new_phone_sent',
    opened: false,
    core: _core,
    page: () => const SizedBox.shrink(),
    act: (tester) async {
      await _open(tester);
      AllSent.note(tester.element(find.byType(NewPhonePage)), _other.deviceId);
      await settle(tester);
    },
  );

  _picture(
    'new_phone_over',
    _core,
    then: (core) => core.phone.showNewPhone(null),
  );

  _picture(
    'new_phone_over_key',
    () => _core(isKeyIdentity: true),
    then: (core) => core.phone.showNewPhone(null),
  );

  testWidgets('a login passphrase stops the other phone', (tester) async {
    final core = _core();
    await _start(tester, core);
    expect(find.text('Galaxy S26'), findsOneWidget);
    _expectText('这台手机会退出登录');
    _expectText('有人看得到你邮箱里的验证码');

    await tapOn(tester, _guard);
    expect(find.byType(SetLoginGuardPage), findsOneWidget);
    await typeInto(tester, key('guard.typed'), _passphrase);
    await typeInto(tester, key('guard.again'), _passphrase);
    await tapOn(tester, key('guard.go'));

    expect(core.phone.account!.loginGuard, _passphrase);
    expect(core.session.value.newPhone, isNull);
    expect(_over, findsOneWidget);
    expect(key('newPhone.replaceKey'), findsNothing);
    // Setting it does not keep anybody out of the mailbox.
    _expectText('还没有换邮箱密码的，现在就换');

    await tapOn(tester, key('newPhone.done'));
    expect(belowPage, findsOneWidget);
  });

  testWidgets('one who knows the login passphrase is stopped by another one', (
    tester,
  ) async {
    final core = _core(login: _phoneNumber, guard: 'correct horse battery');
    await _start(tester, core);
    _expectText('有人收得到你的短信，还知道登录保护口令');

    await tapOn(tester, _guard);
    await typeInto(tester, key('guard.typed'), _passphrase);
    await typeInto(tester, key('guard.again'), _passphrase);
    await tapOn(tester, key('guard.go'));
    // The server has it changed only by whoever gets a code.
    expect(find.byType(CodeReauthPage), findsOneWidget);
    await tapOn(tester, key('reauth.send'));
    await withClock(
      Clock.fixed(pictureTime),
      () => typeInto(tester, key('code.field'), MockCodeCheck.code),
    );

    expect(core.phone.account!.loginGuard, _passphrase);
    expect(_over, findsOneWidget);
    _expectText('问问运营商');
  });

  testWidgets('sets no login passphrase for somebody who picked the phone up', (
    tester,
  ) async {
    final core = _core();
    final system = await _start(tester, core);
    system.owner = OwnerCheck.closed;
    await tapOn(tester, _guard);
    expect(find.byType(SetLoginGuardPage), findsNothing);
    expect(core.session.value.newPhone, isNotNull);
  });

  testWidgets('an account of a login service removes the other phone', (
    tester,
  ) async {
    for (final (login, name) in [(_google, 'Google'), (_apple, 'Apple')]) {
      final core = _core(login: login);
      await _start(tester, core);
      expect(_guard, findsNothing);
      _expectText('有人进了你的 $name 账号');

      await tapOn(tester, _remove);
      expect(find.byType(ServiceReauthPage), findsOneWidget);
      expect(_devices(core), ['HERE', 'NEW']);
      await tapOn(tester, key('service.go'));

      expect(_devices(core), ['HERE']);
      expect(_over, findsOneWidget);
      _expectText('还没有换 $name 账号密码的，现在就换');
    }
  });

  testWidgets('a key identity removes it after one question', (tester) async {
    final core = _core(isKeyIdentity: true);
    await _start(tester, core);
    expect(_guard, findsNothing);
    _expectText('有人拿到了你的 12 个词或者密钥文件');

    await tapOn(tester, _remove);
    await tapOn(tester, refuse);
    expect(_devices(core), ['HERE', 'NEW']);

    await tapOn(tester, _remove);
    await tapOn(tester, agree);
    expect(_devices(core), ['HERE']);
    expect(_over, findsOneWidget);
    _expectText('随时能再登录');
    await tapOn(tester, key('newPhone.replaceKey'));
    expect(find.byType(ReplaceKeyPage), findsOneWidget);
  });

  testWidgets('says why it could not be removed', (tester) async {
    final core = _core(isKeyIdentity: true);
    await _start(tester, core);
    core.phone.serverError = MockErrors.offline;
    await tapOn(tester, _remove);
    await tapOn(tester, agree);
    _expectText('网络');
    expect(_over, findsNothing);
    expect(core.session.value.newPhone, isNotNull);
  });

  testWidgets('the name of the other phone is on one line and has an end', (
    tester,
  ) async {
    final core = _core(
      newPhone: NewPhone(deviceId: 'NEW', name: '你自己的手机\n\n放心${'！' * 100}'),
    );
    await _start(tester, core);
    expect(find.textContaining('\n放心'), findsNothing);
    expect(find.textContaining(RegExp('^你自己的手机 放心！+…\$')), findsOneWidget);
    _expectText('名字是它自己报的，不能当真');
  });

  testWidgets('is over for the user before this phone hears of it', (
    tester,
  ) async {
    final core = _core(isKeyIdentity: true);
    await _start(tester, core);
    final session = core.session.value;
    await tapOn(tester, _remove);
    await tapOn(tester, agree);
    core.session.value = session;
    await settle(tester);
    expect(_over, findsOneWidget);

    // Unless somebody begins once more.
    core.phone.showNewPhone(const NewPhone(deviceId: 'NEXT'));
    await settle(tester);
    expect(_over, findsNothing);
  });

  testWidgets('says when the other phone gives up', (tester) async {
    final core = _core();
    await _start(tester, core);
    expect(_over, findsNothing);

    core.phone.showNewPhone(null);
    await settle(tester);
    expect(_over, findsOneWidget);
    _expectText('账号还在这台手机上');

    // And when there is another one.
    core.phone.showNewPhone(const NewPhone(deviceId: 'NEXT'));
    await settle(tester);
    expect(_over, findsNothing);
    expect(find.text('没有名字的设备'), findsOneWidget);
  });

  testWidgets('says the same of a suspended account', (tester) async {
    final core = _core();
    core.phone.suspend(MockPhone.suspension());
    await _start(tester, core);
    expect(find.text('Galaxy S26'), findsOneWidget);
    expect(_remove, findsOneWidget);
    expect(find.byType(ReadOnlyPage), findsNothing);
    core.phone.showNewPhone(null);
    await settle(tester);
    expect(_over, findsOneWidget);
  });

  testWidgets('says what to do once the other phone has the account', (
    tester,
  ) async {
    final core = _core();
    await _start(tester, core);
    core.session.value = const SessionState(
      phase: SessionPhase.readOnly,
      userId: '@me:usir.example',
      reason: SessionReason.deviceGone,
    );
    await settle(tester);
    expect(find.byType(ReadOnlyPage), findsOneWidget);
    expect(find.text('账号不在这台手机上了'), findsOneWidget);
    expect(_over, findsNothing);
  });
}
