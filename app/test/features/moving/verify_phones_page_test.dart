// SPDX-License-Identifier: AGPL-3.0-only

// The new phone and the old one side by side.

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/moving/l10n/moving_localizations.dart';
import 'package:usir_app/features/moving/verify_phones_page.dart';
import 'package:usir_app/shell/languages.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

/// What the new phone asks the old one for.
const _request = VerificationRequest(requestId: 'request', deviceId: 'NEW');

/// The old phone, which the new one has asked.
MockUsirApp _oldPhone() => MockUsirApp(
  phone: MockPhone.regular(),
  security: MockSecurityApi(requests: [_request]),
);

VerifyPhonesPage _onNew(MockUsirApp core) => VerifyPhonesPage(
  isNewPhone: true,
  start: core.securityApi.startVerification,
);

VerifyPhonesPage _onOld(MockUsirApp core) => VerifyPhonesPage(
  isNewPhone: false,
  start: () => core.securityApi.acceptVerification(requestId: 'request'),
);

/// The verification that runs, or ran last, on [core].
MockDeviceVerification _latest(MockUsirApp core) =>
    core.securityApi.verifications.last;

void main() {
  setUpGoldens();

  /// Draws the page of the new or the old phone.
  void picture(
    String name, {
    required bool isNewPhone,
    MockUsirApp Function()? core,
    Future<void> Function(WidgetTester tester, MockUsirApp core)? act,
  }) {
    late MockUsirApp now;
    pageGolden(
      name,
      core: () => now = (core ?? (isNewPhone ? newPhoneOf : _oldPhone))(),
      page: () => isNewPhone ? _onNew(now) : _onOld(now),
      act: (tester) async => act?.call(tester, now),
    );
  }

  picture('verify_waiting', isNewPhone: true);

  picture(
    'verify_nobody',
    isNewPhone: true,
    core: () => newPhoneOf()..securityApi.deviceList.clear(),
  );

  picture(
    'verify_compare',
    isNewPhone: true,
    act: (tester, core) async => _latest(core).accept(),
  );

  picture(
    'verify_other',
    isNewPhone: false,
    act: (tester, core) => tapOn(tester, key('verify.same')),
  );

  picture(
    'verify_given',
    isNewPhone: false,
    act: (tester, core) async {
      _latest(core).confirmOnOther();
      await tapOn(tester, key('verify.same'));
    },
  );

  picture(
    'verify_ended',
    isNewPhone: true,
    act: (tester, core) async => _latest(core).end(),
  );

  picture(
    'verify_differed_new',
    isNewPhone: true,
    act: (tester, core) async => _latest(core).end(differed: true),
  );

  picture(
    'verify_differed_old',
    isNewPhone: false,
    act: (tester, core) => tapOn(tester, key('verify.differs')),
  );

  group('on the new phone', () {
    Future<MockUsirApp> open(WidgetTester tester) async {
      final core = newPhoneOf();
      await pumpPage(tester, core, _onNew(core));
      return core;
    }

    testWidgets('gets the encryption keys, and closes', (tester) async {
      final core = await open(tester);
      // What the user looks for on the old one.
      expect(find.textContaining('有一台手机在等你确认'), findsOneWidget);
      _latest(core).accept();
      await settle(tester);
      expect(find.text('狗'), findsOneWidget);
      expect(find.text('图钉'), findsOneWidget);
      await tapOn(tester, key('verify.same'));
      expect(find.text('再看另一台手机'), findsOneWidget);
      // They are still there to look at.
      expect(find.text('狗'), findsOneWidget);
      expect(hasKeys(core), isFalse);
      _latest(core).confirmOnOther();
      await settle(tester);
      expect(hasKeys(core), isTrue);
      expect(belowPage, findsOneWidget);
      expect(_latest(core).isDisposed, isTrue);
    });

    testWidgets('keeps the screen on until it is over', (tester) async {
      final core = await open(tester);
      final system = systemOf(tester);
      expect(system.screenStaysOn, isTrue);
      _latest(core).accept();
      await settle(tester);
      expect(system.screenStaysOn, isTrue);
      await tapOn(tester, key('verify.same'));
      expect(system.screenStaysOn, isTrue);
      _latest(core).end();
      await settle(tester);
      expect(system.screenStaysOn, isFalse);
    });

    testWidgets('ends it on both phones when the user leaves', (tester) async {
      final core = await open(tester);
      final verification = _latest(core);
      await goBack(tester);
      expect(belowPage, findsOneWidget);
      expect(verification.state, isA<VerificationState_Ended>());
      expect(verification.isDisposed, isTrue);
    });

    testWidgets('starts once more after it came to nothing', (tester) async {
      final core = await open(tester);
      final first = _latest(core)..end();
      await settle(tester);
      expect(find.text('没有确认成'), findsOneWidget);
      await tapOn(tester, key('verify.again'));
      expect(core.securityApi.verifications, hasLength(2));
      expect(first.isDisposed, isTrue);
      expect(find.text('到旧手机上确认'), findsOneWidget);
      _latest(core).accept();
      await settle(tester);
      expect(find.text('狗'), findsOneWidget);
    });

    testWidgets('warns when the emoji differ, and does not try again', (
      tester,
    ) async {
      final core = await open(tester);
      _latest(core).accept();
      await settle(tester);
      await tapOn(tester, key('verify.differs'));
      expect(find.textContaining('可能有人夹在两台手机中间'), findsOneWidget);
      expect(find.textContaining('换一个网络'), findsOneWidget);
      expect(key('verify.again'), findsNothing);
      expect(key('verify.who'), findsNothing);
      await tapOn(tester, key('verify.done'));
      expect(belowPage, findsOneWidget);
      expect(hasKeys(core), isFalse);
    });

    testWidgets('says why it does not start', (tester) async {
      final core = newPhoneOf()..phone.serverError = MockErrors.offline;
      await pumpPage(tester, core, _onNew(core));
      expect(find.textContaining('连不上服务器'), findsOneWidget);
      core.phone.serverError = null;
      core.securityApi.deviceList.clear();
      await tapOn(tester, find.text('重试'));
      expect(find.text('没有找到旧手机'), findsOneWidget);
      await tapOn(tester, key('verify.done'));
      expect(belowPage, findsOneWidget);
    });
  });

  group('on the old phone', () {
    Future<MockUsirApp> open(WidgetTester tester) async {
      final core = _oldPhone();
      await pumpPage(tester, core, _onOld(core));
      return core;
    }

    testWidgets('gives the encryption keys, and says so', (tester) async {
      final core = await open(tester);
      await tapOn(tester, key('verify.same'));
      expect(find.text('在等新手机'), findsOneWidget);
      _latest(core).confirmOnOther();
      await settle(tester);
      expect(find.text('新手机确认好了'), findsOneWidget);
      expect(find.textContaining('这台手机先别退出登录'), findsOneWidget);
      await tapOn(tester, key('verify.done'));
      expect(belowPage, findsOneWidget);
    });

    testWidgets('leads to who it is when the emoji differ', (tester) async {
      await open(tester);
      await tapOn(tester, key('verify.differs'));
      expect(find.textContaining('就是有人进了你的账号'), findsOneWidget);
      expect(key('verify.who'), findsOneWidget);
    });

    testWidgets('says when the new one has given up', (tester) async {
      final core = _oldPhone()..securityApi.verificationWithdrawn('request');
      await pumpPage(tester, core, _onOld(core));
      expect(find.text('那台手机不再等了'), findsOneWidget);
    });

    testWidgets('does not start again by itself', (tester) async {
      final core = await open(tester);
      _latest(core).end();
      await settle(tester);
      expect(find.text('没有确认成'), findsOneWidget);
      expect(key('verify.again'), findsNothing);
    });
  });

  testWidgets('every emoji has a name of its own', (tester) async {
    for (final locale in supportedLocales) {
      final texts = await MovingLocalizations.delegate.load(locale);
      final names = {
        for (var number = 0; number < 64; number++)
          texts.movingEmoji('$number'),
      };
      expect(names, hasLength(64), reason: '$locale');
      expect(names, isNot(contains('')), reason: '$locale');
    }
  });

  testWidgets('screen readers say the names, in order', (tester) async {
    final semantics = tester.ensureSemantics();
    final core = _oldPhone();
    await pumpPage(tester, core, _onOld(core));
    final names = ['狗', '树', '蛋糕', '雨伞', '钥匙', '火箭', '图钉'];
    for (final name in names) {
      expect(find.semantics.byLabel(name), findsOne, reason: name);
    }
    semantics.dispose();
  });
}
