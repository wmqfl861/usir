// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/push.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/me/notifications_page.dart';
import 'package:usir_app/platform/push.dart';

import '../../support/fake_push.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

const _google = PushState(way: PushWay.google(), registered: true);

/// The demo with a phone whose notices come as [state] says.
MockUsirApp _demo([PushState state = const PushState(registered: false)]) =>
    demoCore()..pushApi.now.value = state;

/// The ways that the page offers, by their keys.
final _ways = {
  null: key('notifications.auto'),
  NoticeWay.google: key('notifications.google'),
  NoticeWay.unifiedPush: key('notifications.unifiedPush'),
  NoticeWay.ownConnection: key('notifications.own'),
};

void main() {
  setUpGoldens();

  for (final (name, core, push) in [
    (
      'notifications_google',
      () => _demo(_google),
      () => FakePush(maker: PhoneMaker.samsung),
    ),
    (
      'notifications_not_allowed',
      _demo,
      () => FakePush(problem: NoticeProblem.notAllowed),
    ),
    (
      'notifications_no_service',
      _demo,
      () => FakePush(
        possible: [NoticeWay.ownConnection],
        problem: NoticeProblem.noService,
      ),
    ),
    (
      'notifications_not_supported',
      _demo,
      () => FakePush(
        possible: [NoticeWay.unifiedPush, NoticeWay.ownConnection],
        problem: NoticeProblem.serviceNotSupported,
      ),
    ),
    (
      'notifications_own_connection',
      _demo,
      () => FakePush(
        possible: [NoticeWay.ownConnection],
        chosen: NoticeWay.ownConnection,
        maker: PhoneMaker.huawei,
        problem: NoticeProblem.heldBack,
      ),
    ),
  ]) {
    pageGolden(
      name,
      core: core,
      push: push,
      page: () => const NotificationsPage(),
    );
  }

  /// The page on a phone that does [push], in the demo.
  Future<MockUsirApp> show(
    WidgetTester tester,
    PhonePush push, [
    PushState state = const PushState(registered: false),
  ]) async {
    final core = _demo(state);
    await showCore(tester, core, const NotificationsPage(), push: push);
    return core;
  }

  /// The ways whose row is as [test] says.
  List<NoticeWay?> where(
    WidgetTester tester,
    bool Function(ChoiceRow row) test,
  ) => [
    for (final MapEntry(key: way, value: row) in _ways.entries)
      if (test(tester.widget(row))) way,
  ];

  /// The way that is chosen on the page, alone in the list.
  List<NoticeWay?> chosen(WidgetTester tester) =>
      where(tester, (row) => row.selected);

  /// Those that can be chosen.
  List<NoticeWay?> offered(WidgetTester tester) =>
      where(tester, (row) => row.onTap != null);

  testWidgets('the user chooses how notices come', (tester) async {
    final push = FakePush(
      possible: NoticeWay.values,
      chosen: NoticeWay.unifiedPush,
    );
    await show(tester, push);
    expect(chosen(tester), [NoticeWay.unifiedPush]);
    expect(offered(tester), _ways.keys);
    for (final way in [null, NoticeWay.google, NoticeWay.unifiedPush]) {
      await tapOn(tester, _ways[way]!);
      expect(push.ways.value.chosen, way);
      expect(chosen(tester), [way]);
    }
  });

  testWidgets('says why a way cannot be chosen', (tester) async {
    final push = FakePush(possible: [NoticeWay.ownConnection]);
    await show(tester, push);
    expect(chosen(tester), [null]);
    expect(offered(tester), [null, NoticeWay.ownConnection]);
    expect(find.text('这台手机没有 Google 服务。'), findsOneWidget);
    expect(find.textContaining('要先装一个分发应用'), findsOneWidget);
    // The user has installed one, and comes back.
    push.ways.value = const NoticeWays(
      possible: [NoticeWay.unifiedPush, NoticeWay.ownConnection],
    );
    await settle(tester);
    expect(offered(tester), contains(NoticeWay.unifiedPush));
    expect(find.textContaining('要先装一个分发应用'), findsNothing);
  });

  testWidgets('says which way is in use', (tester) async {
    final push = FakePush(possible: NoticeWay.values);
    final core = await show(tester, push);
    expect(find.textContaining('现在'), findsNothing);

    for (final (state, text) in [
      (_google, '现在用的是 Google 的推送。'),
      (
        const PushState(
          way: PushWay.unifiedPush(service: 'ntfy.sh'),
          registered: true,
        ),
        '推送服务是 ntfy.sh。',
      ),
      (const PushState(way: PushWay.google(), registered: false), '登记好了才收得到提醒'),
    ]) {
      core.pushApi.now.value = state;
      await settle(tester);
      expect(find.textContaining(text), findsOneWidget);
    }

    // What the server still knows helps nobody.
    push.problem.value = NoticeProblem.noService;
    core.pushApi.now.value = _google;
    await settle(tester);
    expect(find.textContaining('现在用的是'), findsNothing);

    // The core library knows nothing of the connection of the app.
    core.pushApi.now.value = const PushState(registered: false);
    await tapOn(tester, _ways[NoticeWay.ownConnection]!);
    expect(find.textContaining('现在由 App 自己连着你的服务器'), findsOneWidget);
  });

  testWidgets('leads to the settings of the phone when notices are off', (
    tester,
  ) async {
    final push = FakePush(
      maker: PhoneMaker.samsung,
      problem: NoticeProblem.notAllowed,
    );
    await show(tester, push);
    expect(find.text('手机没有允许 App 显示通知'), findsOneWidget);
    // One thing after the other.
    expect(key('notifications.background'), findsNothing);
    await tapOn(tester, key('notifications.settings'));
    expect(push.settingsOpened, 1);
  });

  for (final (choice, text) in [
    (NoticeWay.google, '这台手机上已经没有 Google 服务'),
    (NoticeWay.unifiedPush, '手机上已经没有分发应用'),
  ]) {
    testWidgets('says that the phone has ${choice.name} no more', (
      tester,
    ) async {
      final push = FakePush(
        possible: [
          for (final way in NoticeWay.values)
            if (way != choice) way,
        ],
        chosen: choice,
        problem: NoticeProblem.noService,
      );
      await show(tester, push);
      expect(find.textContaining(text), findsOneWidget);
      expect(find.textContaining('没有给出地址'), findsNothing);
      expect(key('notifications.useOwn'), findsOneWidget);
    });
  }

  for (final (problem, choice, text) in [
    (NoticeProblem.noService, null, 'Google 的推送和 UnifiedPush 现在都用不了'),
    (NoticeProblem.noService, NoticeWay.google, 'Google 的推送现在用不了'),
    (NoticeProblem.noService, NoticeWay.unifiedPush, '分发应用没有给出地址'),
    (
      NoticeProblem.serviceNotSupported,
      NoticeWay.unifiedPush,
      '支持的有 updates.push.services.mozilla.com、ntfy.sh、up.conversations.im。',
    ),
  ]) {
    testWidgets('the app stays connected where ${problem.name} is the '
        'matter with ${choice?.name ?? 'all others'}', (tester) async {
      final push = FakePush(
        possible: NoticeWay.values,
        chosen: choice,
        problem: problem,
      );
      await show(tester, push);
      expect(find.text('App 没有打开时，收不到提醒'), findsOneWidget);
      expect(find.textContaining(text), findsOneWidget);
      expect(key('notifications.battery'), findsNothing);

      await tapOn(tester, key('notifications.useOwn'));
      expect(push.ways.value.chosen, NoticeWay.ownConnection);
      expect(find.byType(NoticeCard), findsNothing);
      expect(key('notifications.battery'), findsOneWidget);
    });
  }

  testWidgets('an iPhone has nothing to choose from', (tester) async {
    final push = FakePush(possible: []);
    final core = await show(tester, push);
    core.pushApi.now.value = const PushState(
      way: PushWay.apple(),
      registered: true,
    );
    await settle(tester);
    expect(
      find.byType(ChoiceRow),
      findsNWidgets(NotificationContent.values.length),
    );
    expect(find.byType(NoticeCard), findsNothing);

    push.problem.value = NoticeProblem.noService;
    await settle(tester);
    expect(find.textContaining('连不上 Apple 的推送服务'), findsOneWidget);
    expect(key('notifications.useOwn'), findsNothing);
    expect(
      find.byType(ChoiceRow),
      findsNWidgets(NotificationContent.values.length),
    );
  });

  testWidgets('guides the user through what the phone has to allow', (
    tester,
  ) async {
    final push = FakePush(
      possible: [NoticeWay.ownConnection],
      problem: NoticeProblem.noService,
    )..allowsToWorkAsleep = false;
    await show(tester, push);
    await tapOn(tester, _ways[NoticeWay.ownConnection]!);

    // The first step, which the user turns down at first.
    await tapOn(tester, key('notifications.battery'));
    expect(find.textContaining('手机会问你'), findsOneWidget);
    push.allowsToWorkAsleep = true;
    await tapOn(tester, key('notifications.battery'));
    expect(find.text('已经允许了。'), findsOneWidget);
    // There is nothing left to ask for.
    final row = tester.widget<SectionRow>(key('notifications.battery'));
    expect(row.onTap, isNull);

    // The second.
    expect(find.textContaining('没有的不用管'), findsOneWidget);
    await tapOn(tester, key('notifications.background'));
    expect(push.makersSettingsOpened, 1);

    // Neither matters with another way.
    await tapOn(tester, _ways[null]!);
    expect(key('notifications.battery'), findsNothing);
    expect(key('notifications.background'), findsNothing);
  });

  for (final (maker, text) in [
    (PhoneMaker.huawei, '应用启动管理'),
    (PhoneMaker.xiaomi, '自启动设置'),
    (PhoneMaker.oppo, '自启动设置'),
    (PhoneMaker.vivo, '自启动设置'),
    (PhoneMaker.samsung, '点加号'),
  ]) {
    testWidgets('says what to allow on phones like those of ${maker.name}, '
        'whichever way the notices take', (tester) async {
      final push = FakePush(maker: maker);
      await show(tester, push);
      expect(find.text('提醒来得晚，或者没有来的时候'), findsOneWidget);
      expect(key('notifications.battery'), findsNothing);
      expect(find.textContaining(text), findsOneWidget);
      await tapOn(tester, key('notifications.background'));
      expect(push.makersSettingsOpened, 1);

      await tapOn(tester, _ways[NoticeWay.ownConnection]!);
      expect(find.text('再做两件事，提醒才来得及时'), findsOneWidget);
      expect(find.textContaining(text), findsOneWidget);
    });
  }
}
