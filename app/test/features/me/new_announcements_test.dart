// SPDX-License-Identifier: AGPL-3.0-only

// What the operator announces, after the start of the app.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/me/about_page.dart';
import 'package:usir_app/features/me/new_announcements.dart';
import 'package:usir_app/shell/home_tabs.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

/// Starts the app on [core], which has an account.
Future<void> _start(WidgetTester tester, MockUsirApp core) =>
    withClock(Clock.fixed(pictureTime), () async {
      await tester.pumpWidget(
        UsirShell(
          // A new state every time.
          key: UniqueKey(),
          core: core,
          system: FakeSystem(core),
          locale: const Locale('zh'),
          home: const HomeTabs(),
        ),
      );
      await settle(tester);
    });

Announcement _announce(String id, {int updatedAtMs = 1}) => Announcement(
  id: id,
  body: '公告 $id 第 $updatedAtMs 版',
  updatedAtMs: updatedAtMs,
  unread: true,
);

/// The core of a phone whose server announces [announcements].
MockUsirApp _core(List<Announcement> announcements, {MockSettingsApi? api}) {
  final core = MockUsirApp(phone: demoPhone(), settings: api);
  core.phone.ownServer!.update(announcements: announcements);
  return core;
}

/// The core library cannot keep what the user has seen.
class _Forgetful extends MockSettingsApi {
  @override
  Future<void> markAnnouncementRead({
    required String announcementId,
    required int updatedAtMs,
  }) async => throw MockErrors.storageFull;
}

final _page = find.byType(NewAnnouncementsPage);
final _seen = key('announcements.seen');

void main() {
  setUpGoldens();

  pageGolden(
    'new_announcements',
    core: demoCore,
    opened: false,
    page: () => const HomeTabs(),
  );

  testWidgets('comes before the tabs until the user has seen it', (
    tester,
  ) async {
    final core = demoCore();
    await _start(tester, core);
    expect(_page, findsOneWidget);
    expect(find.text('周六凌晨升级服务器'), findsOneWidget);
    // Before them the app says in its own words what no operator needs.
    final intro = tester.widget<StepPage>(find.byType(StepPage)).intro;
    expect(intro, contains('用不着你的 12 个词、密钥文件、口令和验证码'));
    // They have seen this one before.
    expect(find.text('使用规则有更新'), findsNothing);

    // Not even when the app starts again before they have closed it.
    await _start(tester, core);
    expect(_page, findsOneWidget);

    await tapOn(tester, _seen);
    expect(_page, findsNothing);
    expect(find.byType(HomeTabs), findsOneWidget);
    await _start(tester, core);
    expect(_page, findsNothing);
  });

  testWidgets('waits until nothing else is in front of the tabs', (
    tester,
  ) async {
    final core = _core(const []);
    await _start(tester, core);
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.about'));
    core.phone.ownServer!.update(announcements: [_announce('a')]);
    await settle(tester);
    expect(_page, findsNothing);
    expect(find.byType(AboutPage), findsOneWidget);

    await goBack(tester);
    expect(_page, findsOneWidget);
    expect(find.text('公告 a 第 1 版'), findsOneWidget);
  });

  testWidgets('shows what comes while the page is open afterwards', (
    tester,
  ) async {
    final core = _core([_announce('a')]);
    await _start(tester, core);
    core.phone.ownServer!.update(
      announcements: [_announce('b'), _announce('a')],
    );
    await settle(tester);
    expect(find.text('公告 b 第 1 版'), findsNothing);

    await tapOn(tester, _seen);
    expect(find.text('公告 b 第 1 版'), findsOneWidget);
    expect(find.text('公告 a 第 1 版'), findsNothing);
    await tapOn(tester, _seen);
    expect(_page, findsNothing);
  });

  testWidgets('shows one again that the operator has changed', (tester) async {
    final core = _core([_announce('a')]);
    await _start(tester, core);
    await tapOn(tester, _seen);
    expect(_page, findsNothing);

    core.phone.ownServer!.update(
      announcements: [_announce('a', updatedAtMs: 2)],
    );
    await settle(tester);
    expect(find.text('公告 a 第 2 版'), findsOneWidget);
  });

  testWidgets('does not come back at once when the phone cannot keep it', (
    tester,
  ) async {
    final core = _core([_announce('a')], api: _Forgetful());
    await _start(tester, core);
    await tapOn(tester, _seen);
    expect(_page, findsNothing);
    // The server says the same again.
    core.phone.ownServer!.update(announcements: [_announce('a')]);
    await settle(tester);
    expect(_page, findsNothing);
    // But the next time the app starts.
    await _start(tester, core);
    expect(_page, findsOneWidget);
  });
}
