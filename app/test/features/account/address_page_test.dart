// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/account/address_page.dart';
import 'package:usir_app/features/account/code_page.dart';
import 'package:usir_app/features/account/login_draft.dart';

import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

AddressPage _page(LoginMethod method, {String? inviteCode}) => AddressPage(
  method: method,
  draft: LoginDraft(
    server: MockServer(inviteCodes: inviteCode == null ? null : {inviteCode})
        .info
        .value,
    inviteCode: TextEditingController(text: inviteCode),
    onLoggedIn: (_) {},
  ),
);

void main() {
  setUpGoldens();

  pageGolden('address_email', page: () => _page(LoginMethod.email));

  pageGolden(
    'address_phone',
    page: () => _page(LoginMethod.phone),
    act: (tester) => typeInto(tester, key('address.field'), '+86 138 0013'),
  );

  pageGolden(
    'address_waiting',
    core: () => newPhone()..authApi.holdHumanChecks = true,
    page: () => _page(LoginMethod.email, inviteCode: 'spring-2026'),
    act: (tester) async {
      await typeInto(tester, key('address.field'), address);
      await tapOn(tester, key('address.send'));
    },
  );

  pageGolden(
    'address_error',
    core: () => newPhone(
      servers: [
        MockServer(inviteCodes: {'summer'}),
      ],
    ),
    page: () => _page(LoginMethod.email, inviteCode: 'spring-2026'),
    act: (tester) async {
      await typeInto(tester, key('address.field'), address);
      await tapOn(tester, key('address.send'));
    },
  );

  testWidgets('sends the code to the address', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    await tapOn(tester, key('welcome.email'));
    expect(canTap(tester, key('address.send')), isFalse);
    await typeInto(tester, key('address.field'), ' Me@Example.org ');
    await tapOn(tester, key('address.send'));
    expect(core.authApi.codesSent, [
      const LoginIdentity.email(address: address),
    ]);
    expect(find.byType(CodePage), findsOneWidget);
    expect(find.textContaining('Me@Example.org'), findsOneWidget);
  });

  testWidgets('sends the code to a phone number', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    await tapOn(tester, key('welcome.phone'));
    // The country code alone is no number.
    expect(canTap(tester, key('address.send')), isFalse);
    expect(find.textContaining('实名登记'), findsOneWidget);

    await typeInto(tester, key('address.field'), '+49 30 901820');
    expect(find.textContaining('实名登记'), findsNothing);
    await typeInto(tester, key('address.field'), '13800138000');
    await tapOn(tester, key('address.send'));
    expect(find.textContaining('+86 138 0013 8000'), findsOneWidget);

    await typeInto(tester, key('address.field'), '+86 138 0013 8000');
    expect(find.textContaining('这个号码收不了短信'), findsNothing);
    await tapOn(tester, key('address.send'));
    expect(core.authApi.codesSent, [
      const LoginIdentity.phone(number: '+8613800138000'),
    ]);
  });

  testWidgets('the puzzle of the server is solved meanwhile', (tester) async {
    final core = newPhone()..authApi.holdHumanChecks = true;
    await startApp(tester, core);
    await tapOn(tester, key('welcome.email'));
    final task = core.authApi.humanChecks.single
      ..report(
        TaskProgress(
          done: BigInt.from(30),
          total: BigInt.from(100),
          stage: 'human_check',
        ),
      );
    await typeInto(tester, key('address.field'), address);
    expect(find.byType(LinearProgressIndicator), findsNothing);

    // Only now does the user wait for it.
    await tapOn(tester, key('address.send'));
    double? shown() => tester
        .widget<LinearProgressIndicator>(find.byType(LinearProgressIndicator))
        .value;
    expect(shown(), closeTo(0.3, 0.001));
    task.report(
      TaskProgress(
        done: BigInt.from(180),
        total: BigInt.from(100),
        stage: 'human_check',
      ),
    );
    await settle(tester);
    expect(shown(), lessThan(1));
    expect(core.authApi.codesSent, isEmpty);

    task.finish();
    await settle(tester);
    expect(core.authApi.codesSent, hasLength(1));
    expect(find.byType(CodePage), findsOneWidget);
  });

  testWidgets('asks for the invite code where one is needed', (tester) async {
    final core = newPhone(
      servers: [
        MockServer(inviteCodes: {'summer'}),
      ],
    );
    await startApp(tester, core);
    await tapOn(tester, key('welcome.email'));
    await typeInto(tester, key('address.field'), address);
    await typeInto(tester, key('login.inviteCode'), 'spring');
    await tapOn(tester, key('address.send'));
    expect(find.textContaining('这个邀请码用不了'), findsOneWidget);

    // It is still there when the user tries another way.
    await typeInto(tester, key('login.inviteCode'), 'summer');
    await goBack(tester);
    await tapOn(tester, key('welcome.phone'));
    expect(find.text('summer'), findsOneWidget);
    await typeInto(tester, key('address.field'), '+86 138 0013 8000');
    await tapOn(tester, key('address.send'));
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    expect(core.session.value.userId, isNotNull);
  });

  testWidgets('says why no code was sent', (tester) async {
    final core = newPhone();
    await startApp(tester, core);
    await tapOn(tester, key('welcome.email'));
    for (final (typed, error, text) in <(String, UsirError?, String)>[
      ('me@example', null, '这不是完整的邮箱地址'),
      (address, MockLoginErrors.deliveryLimitExceeded, '请 45 秒后再试'),
      (address, MockLoginErrors.deliveryFailed, '验证码没有发出去'),
      (address, MockLoginErrors.methodDisabled, '不再接受用邮箱登录'),
      (address, MockErrors.offline, '连不上服务器'),
    ]) {
      core.authApi.codeError = error;
      await typeInto(tester, key('address.field'), typed);
      await tapOn(tester, key('address.send'));
      expect(find.textContaining(text), findsOneWidget, reason: text);
    }
    expect(find.byType(CodePage), findsNothing);
  });
}
