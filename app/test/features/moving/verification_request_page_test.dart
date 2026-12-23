// SPDX-License-Identifier: AGPL-3.0-only

// The old phone of the account is asked for the encryption keys.

@TestOn('linux')
library;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/moving/verification_request_page.dart';
import 'package:usir_app/features/moving/verify_phones_page.dart';
import 'package:usir_app/shell/navigation.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

const _request = VerificationRequest(
  requestId: 'request',
  deviceId: 'NEW',
  deviceName: 'Galaxy S26',
);

MockUsirApp _core() => MockUsirApp(
  phone: MockPhone.regular(),
  security: MockSecurityApi(requests: [_request]),
);

void main() {
  setUpGoldens();

  // Opened as in the app, where the strip that leads there makes room.
  late MockUsirApp core;
  pageGolden(
    'verification_request',
    core: () => core = _core(),
    page: SizedBox.shrink,
    act: (tester) => tapOn(tester, key('newPhone.request')),
  );

  pageGolden(
    'verification_request_gone',
    core: () => core = _core(),
    page: SizedBox.shrink,
    act: (tester) async {
      await tapOn(tester, key('newPhone.request'));
      core.securityApi.verificationWithdrawn(_request.requestId);
    },
  );

  /// What the page has closed with; empty as long as it is open.
  final closedWith = <bool?>[];
  setUp(closedWith.clear);

  Future<MockUsirApp> open(WidgetTester tester) async {
    final core = _core();
    await pumpPage(tester, core, const SizedBox.shrink());
    final below = tester.element(find.byType(SizedBox).last);
    openPage<bool>(
      below,
      const VerificationRequestPage(request: _request),
    ).then(closedWith.add);
    await settle(tester);
    return core;
  }

  testWidgets('says what is at stake before anything happens', (tester) async {
    final core = await open(tester);
    expect(find.text('Galaxy S26'), findsOneWidget);
    expect(find.textContaining('名字是它自己报的'), findsOneWidget);
    expect(find.textContaining('就能看你的全部消息'), findsOneWidget);
    expect(find.text('有人叫你这样做？'), findsOneWidget);
    expect(core.securityApi.verifications, isEmpty);
    expect(core.securityApi.requests, hasLength(1));
  });

  testWidgets('only the owner of the phone goes on', (tester) async {
    final core = await open(tester);
    final system = systemOf(tester)..owner = OwnerCheck.closed;
    await tapOn(tester, key('request.me'));
    expect(system.ownerReasons.single, '把加密密钥交给新手机');
    expect(core.securityApi.verifications, isEmpty);
    expect(key('request.me'), findsOneWidget);

    system.owner = OwnerCheck.confirmed;
    await tapOn(tester, key('request.me'));
    expect(find.byType(VerifyPhonesPage), findsOneWidget);
    await tapOn(tester, key('verify.same'));
    core.securityApi.verifications.single.confirmOnOther();
    await settle(tester);
    await tapOn(tester, key('verify.done'));
    expect(closedWith, [null]);
  });

  testWidgets('leads on when it is somebody else', (tester) async {
    final core = await open(tester);
    await tapOn(tester, key('request.notMe'));
    expect(core.securityApi.requests, isEmpty);
    expect(core.securityApi.verifications, isEmpty);
    expect(closedWith, [false]);
  });

  testWidgets('leads on when the emoji differ', (tester) async {
    await open(tester);
    await tapOn(tester, key('request.me'));
    await tapOn(tester, key('verify.differs'));
    await tapOn(tester, key('verify.who'));
    expect(closedWith, [false]);
  });

  testWidgets('says when the other phone has given up', (tester) async {
    final core = await open(tester);
    core.securityApi.verificationWithdrawn('request');
    await settle(tester);
    expect(find.text('那台手机不再等了'), findsOneWidget);
    expect(key('request.me'), findsNothing);
    await tapOn(tester, key('request.done'));
    expect(closedWith, [null]);
  });

  testWidgets('goes on without the server', (tester) async {
    final core = await open(tester);
    core.phone.serverError = MockErrors.offline;
    await tapOn(tester, key('request.me'));
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    core.phone.serverError = null;
    await tapOn(tester, key('page.retry'));
    expect(find.text('图案和顺序都一样吗？'), findsOneWidget);
  });
}
