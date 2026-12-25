// SPDX-License-Identifier: AGPL-3.0-only

// The login passphrase: setting it, changing it and turning it off.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/code_page.dart';
import 'package:usir_app/features/account/code_reauth_page.dart';
import 'package:usir_app/features/security/login_guard_page.dart';
import 'package:usir_app/features/security/set_login_guard_page.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';

const _old = 'correct horse battery';
const _new = 'four unrelated words';

final _set = pictureTime.subtract(const Duration(days: 40));

/// A phone whose account logs in with [login] and has the passphrase
/// [guard], which somebody got wrong [wrong] times.
MockPhone _phone({
  LoginIdentity login = MockPhone.defaultIdentity,
  String? guard,
  int wrong = 0,
}) {
  final phone = MockPhone.regular(loginIdentity: login);
  phone.account!
    ..loginGuard = guard
    ..guardSetAtMs = guard == null ? null : _set.millisecondsSinceEpoch
    ..wrongGuards = wrong
    ..lastWrongGuardAtMs = wrong == 0
        ? null
        : pictureTime.subtract(const Duration(hours: 3)).millisecondsSinceEpoch;
  return phone;
}

/// Shows the page of [phone], and gives the phone around it.
Future<FakeSystem> _start(WidgetTester tester, MockPhone phone) async {
  await showOn(tester, phone, const LoginGuardPage());
  return systemOf(tester);
}

Future<void> _type(WidgetTester tester, String typed, [String? again]) async {
  await typeInto(tester, key('guard.typed'), typed);
  await typeInto(tester, key('guard.again'), again ?? typed);
}

/// Has the code sent, and gives the right one.
Future<void> _confirm(WidgetTester tester) async {
  await tapOn(tester, key('reauth.send'));
  await withClock(
    Clock.fixed(pictureTime),
    () => typeInto(tester, key('code.field'), MockCodeCheck.code),
  );
}

void main() {
  setUpGoldens();

  pageGolden(
    'login_guard_off',
    core: () => MockUsirApp(phone: _phone()),
    page: () => const LoginGuardPage(),
  );

  pageGolden(
    'login_guard_on',
    core: () => MockUsirApp(phone: _phone(guard: _old)),
    page: () => const LoginGuardPage(),
  );

  pageGolden(
    'login_guard_wrong',
    core: () => MockUsirApp(
      phone: _phone(
        login: const LoginIdentity.phone(number: '+8613800138000'),
        guard: _old,
        wrong: 3,
      ),
    ),
    page: () => const LoginGuardPage(),
  );

  pageGolden(
    'set_login_guard',
    core: () => MockUsirApp(phone: _phone()),
    page: () => const SetLoginGuardPage(changes: false),
    act: (tester) async {
      await _type(tester, '12345678');
      await tapOn(tester, key('guard.go'));
    },
  );

  testWidgets('an account without one sets it at once', (tester) async {
    final phone = _phone();
    final system = await _start(tester, phone);
    expect(find.text('没有设'), findsOneWidget);
    expect(key('guard.remove'), findsNothing);

    await tapOn(tester, key('guard.set'));
    expect(system.ownerReasons, ['设一个登录保护口令']);
    expect(find.byType(SetLoginGuardPage), findsOneWidget);
    bool canGo() => canTap(tester, key('guard.go'));
    expect(canGo(), isFalse);
    await _type(tester, '7 chars');
    expect(canGo(), isFalse);
    await _type(tester, _new, 'four unrelated wards');
    expect(find.text('和上面的不一样'), findsOneWidget);
    expect(canGo(), isFalse);
    // Nothing is wrong yet while it is being typed.
    await _type(tester, _new, 'four unr');
    expect(find.text('和上面的不一样'), findsNothing);
    expect(canGo(), isFalse);

    // The server does not count the spaces around it.
    await _type(tester, '$_new ');
    await withClock(
      Clock.fixed(pictureTime),
      () => tapOn(tester, key('guard.go')),
    );
    expect(phone.account!.loginGuard, _new);
    expect(find.byType(SetLoginGuardPage), findsNothing);
    expect(find.byType(CodeReauthPage), findsNothing);
    expect(find.text('登录保护口令设好了'), findsOneWidget);
    expect(find.text('已设'), findsOneWidget);
    expect(find.text('2026年7月1日 14:30'), findsOneWidget);
  });

  testWidgets('the server takes none that is easy to guess', (tester) async {
    final phone = _phone();
    await _start(tester, phone);
    await tapOn(tester, key('guard.set'));
    await _type(tester, '12345678');
    await tapOn(tester, key('guard.go'));
    expect(find.textContaining('太好猜了'), findsOneWidget);
    expect(phone.account!.loginGuard, isNull);

    await _type(tester, _new);
    expect(find.textContaining('太好猜了'), findsNothing);
    await tapOn(tester, key('guard.go'));
    expect(phone.account!.loginGuard, _new);
  });

  testWidgets('changing it takes a code and not the old one', (tester) async {
    final phone = _phone(guard: _old);
    final system = await _start(tester, phone);
    await tapOn(tester, key('guard.set'));
    expect(system.ownerReasons, ['更改登录保护口令']);
    await _type(tester, _new);
    await tapOn(tester, key('guard.go'));

    // It says first what the code is for, and does not count yet.
    expect(find.byType(CodeReauthPage), findsOneWidget);
    expect(find.textContaining('新的口令才算数'), findsOneWidget);
    expect(find.text('me@example.org'), findsOneWidget);
    await tapOn(tester, key('reauth.send'));
    expect(find.text('更改口令'), findsOneWidget);
    expect(phone.account!.loginGuard, _old);

    // Whoever goes back has changed nothing.
    await goBack(tester);
    expect(find.byType(SetLoginGuardPage), findsOneWidget);
    expect(phone.account!.loginGuard, _old);

    await tapOn(tester, key('guard.go'));
    await _confirm(tester);
    expect(phone.account!.loginGuard, _new);
    expect(find.byType(SetLoginGuardPage), findsNothing);
    expect(find.byType(CodePage), findsNothing);
    expect(find.text('登录保护口令设好了'), findsOneWidget);
    expect(find.text('2026年7月1日 14:30'), findsOneWidget);
  });

  testWidgets('it can be turned off with a code', (tester) async {
    final phone = _phone(guard: _old);
    final system = await _start(tester, phone);
    await tapOn(tester, key('guard.remove'));
    expect(system.ownerReasons, ['关掉登录保护口令']);
    expect(find.textContaining('只要验证码'), findsOneWidget);
    await _confirm(tester);
    expect(phone.account!.loginGuard, isNull);
    expect(find.byType(CodeReauthPage), findsNothing);
    expect(find.text('登录保护口令关掉了'), findsOneWidget);
    expect(find.text('没有设'), findsOneWidget);
    expect(key('guard.remove'), findsNothing);
  });

  testWidgets('one that another device has turned off is just gone', (
    tester,
  ) async {
    final phone = _phone(guard: _old);
    await _start(tester, phone);
    phone.account!.loginGuard = null;
    await tapOn(tester, key('guard.remove'));
    expect(find.byType(CodeReauthPage), findsNothing);
    expect(find.text('没有设'), findsOneWidget);
  });

  testWidgets('what the server did without an answer shows afterwards', (
    tester,
  ) async {
    final phone = _phone();
    await _start(tester, phone);
    await tapOn(tester, key('guard.set'));
    await _type(tester, _new);
    phone.serverError = MockErrors.offline;
    await tapOn(tester, key('guard.go'));
    expect(find.textContaining('网络'), findsOneWidget);
    phone.account!.loginGuard = _new;
    phone.serverError = null;
    await goBack(tester);
    expect(find.text('已设'), findsOneWidget);

    await tapOn(tester, key('guard.remove'));
    phone.account!.loginGuard = null;
    await goBack(tester);
    expect(find.text('没有设'), findsOneWidget);
    expect(key('guard.remove'), findsNothing);
  });

  testWidgets('nobody else gets further, with the phone in their hands', (
    tester,
  ) async {
    final phone = _phone(guard: _old);
    final system = await _start(tester, phone);
    system.owner = OwnerCheck.closed;
    await tapOn(tester, key('guard.set'));
    expect(find.byType(SetLoginGuardPage), findsNothing);
    await tapOn(tester, key('guard.remove'));
    expect(find.byType(CodeReauthPage), findsNothing);
    expect(system.ownerReasons, hasLength(2));
    expect(phone.account!.loginGuard, _old);
  });

  testWidgets('says why it is not there, and asks again', (tester) async {
    final phone = _phone(guard: _old)..serverError = MockErrors.offline;
    await _start(tester, phone);
    expect(find.textContaining('网络'), findsOneWidget);
    expect(key('guard.set'), findsNothing);
    phone.serverError = null;
    await tapOn(tester, key('page.retry'));
    expect(find.text('已设'), findsOneWidget);

    phone.serverError = MockErrors.offline;
    await tapOn(tester, key('guard.remove'));
    expect(find.textContaining('网络'), findsOneWidget);
    expect(find.byType(CodeReauthPage), findsNothing);
    phone.serverError = null;
    await tapOn(tester, key('guard.remove'));
    expect(find.byType(CodeReauthPage), findsOneWidget);
  });

  testWidgets('warns of those who had the code and not the passphrase', (
    tester,
  ) async {
    await _start(tester, _phone(guard: _old, wrong: 3));
    expect(find.text('有人输错过登录保护口令'), findsOneWidget);
    expect(find.textContaining('一共 3 次，最近一次在 2026年7月1日 11:30'), findsOneWidget);
    expect(find.textContaining('换掉邮箱的密码'), findsOneWidget);
    expect(find.textContaining('运营商'), findsNothing);
    // Another passphrase begins the count anew.
    await tapOn(tester, key('guard.set'));
    await _type(tester, _new);
    await tapOn(tester, key('guard.go'));
    await _confirm(tester);
    expect(find.text('有人输错过登录保护口令'), findsNothing);
  });

  testWidgets('hides the screen while one is typed', (tester) async {
    final system = await _start(tester, _phone());
    expect(system.screenHidden, isFalse);
    await tapOn(tester, key('guard.set'));
    expect(system.screenHidden, isTrue);
    await goBack(tester);
    expect(system.screenHidden, isFalse);
  });
}
