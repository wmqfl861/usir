// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/diagnostics.dart';
import 'package:usir_app/core_api/generated/api/push.dart';
import 'package:usir_app/core_api/mock/mock_diagnostics.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/measure/measure_kit.dart';
import 'package:usir_app/features/measure/notices_page.dart';
import 'package:usir_app/platform/push.dart';

import '../../support/page_goldens.dart';
import '../messages/pages.dart';
import 'fakes.dart';

const _server = 'chat.example.org';
const _google = PushState(way: PushWay.google(), registered: true);

/// Those of a phone on which Google's service works.
MeasureKit _kit({FakePhone? phone, String? phoneSettings}) =>
    newKit(phone: phone)
      ..startPush = FakePush.new
      ..settings = MeasureSettings(
        serverName: _server,
        phoneSettings: phoneSettings,
      );

NoticesPage _page(MeasureKit kit) => NoticesPage(kit: kit, push: kit.push);

/// A test that is over in [left], counted from the time of the pictures.
NoticeTest _started({Duration left = Duration.zero}) => NoticeTest.started(
  way: NoticeTestWay.google,
  messages: NoticesPage.day.messages,
  untilMs: pictureTime.add(left).millisecondsSinceEpoch,
);

/// How [count] messages came; every eighth came late, and the last one never.
List<Measurement> _arrived(int count) => [
  for (var n = 1; n < count; n++)
    measured('notice_google', n % 8 == 0 ? 1260000 : 700.0 + n, round: n),
  measured('notice_google', 900000, round: count, error: 'missing'),
];

void main() {
  setUpGoldens();

  // The core library of the page that a picture or a test is about.
  late MockUsirApp core;
  MockUsirApp newCore(
    NoticeTest test, {
    PushState registered = _google,
    List<Measurement> arrived = const [],
  }) {
    core = MockUsirApp(
      diagnostics: MockDiagnosticsApi()
        ..notices = test
        ..arrived = arrived,
    );
    core.pushApi.now.value = registered;
    return core;
  }

  pageGolden(
    'notices',
    page: () => _page(_kit()),
    core: () => newCore(const NoticeTest.none()),
  );

  pageGolden(
    'notices_prepared',
    page: () => _page(_kit(phoneSettings: '自启动关-省电默认')),
    core: () => newCore(const NoticeTest.prepared()),
    size: const Size(360, 1100),
  );

  pageGolden(
    'notices_held_back',
    page: () {
      final kit = _kit();
      (kit.push as FakePush)
        ..ways.value = const NoticeWays(
          possible: [NoticeWay.ownConnection],
          chosen: NoticeWay.ownConnection,
        )
        ..problem.value = NoticeProblem.heldBack;
      return _page(kit);
    },
    core: () => newCore(
      const NoticeTest.prepared(),
      registered: const PushState(registered: false),
    ),
    size: const Size(360, 1100),
  );

  pageGolden(
    'notices_on',
    page: () => _page(_kit(phoneSettings: '自启动关-省电默认')),
    core: () => newCore(
      _started(left: const Duration(hours: 9)),
      arrived: _arrived(31),
    ),
  );

  pageGolden(
    'notices_done',
    page: () => _page(_kit(phoneSettings: '自启动关-省电默认')),
    core: () => newCore(_started(), arrived: _arrived(48)),
    act: (tester) => tapOn(tester, key('measure.end')),
  );

  testWidgets('takes a tester through the whole test', (tester) async {
    final phone = FakePhone();
    final kit = _kit(phone: phone);
    await pumpPage(
      tester,
      newCore(
        const NoticeTest.none(),
        registered: const PushState(registered: false),
      ),
      _page(kit),
    );
    await typeInto(tester, key('measure.serverName'), ' test.example.org ');
    await typeInto(tester, key('measure.inviteCode'), ' let-me-in ');
    await tapOn(tester, key('measure.prepare'));
    expect(kit.settings.serverName, 'test.example.org');

    // Nothing can start before the server knows where the phone is.
    await typeInto(tester, key('measure.phoneSettings'), ' 自启动关 ');
    expect(find.byType(LinearProgressIndicator), findsOneWidget);
    await tapOn(tester, key('measure.start'));
    expect(core.diagnosticsApi.notices, const NoticeTest.prepared());
    core.pushApi.now.value = _google;
    await settle(tester);
    expect(find.byType(LinearProgressIndicator), findsNothing);
    await tapOn(tester, key('measure.hour'));
    await tapOn(tester, key('measure.start'));
    expect(
      core.diagnosticsApi.notices,
      isA<NoticeTest_Started>()
          .having((e) => e.way, 'way', NoticeTestWay.google)
          .having((e) => e.messages, 'messages', 12),
    );
    expect(core.diagnosticsApi.inviteCodes, ['let-me-in', 'let-me-in']);

    // The next day.
    core.diagnosticsApi.arrived = _arrived(12);
    await tapOn(tester, key('measure.look'));
    expect(find.text('谷歌推送'), findsOneWidget);
    await tapOn(tester, key('measure.icon'));
    await tapOn(tester, key('measure.icon.dot'));
    await goBack(tester);
    expect(find.text('只有一个圆点'), findsOneWidget);
    await tapOn(tester, key('measure.end'));
    await tapOn(tester, agree);
    expect(core.diagnosticsApi.notices, const NoticeTest.none());
    final file = kit.log.files().single;
    expect(file.label, 'Example One-自启动关');
    expect(kit.log.read(file), _arrived(12));
    await tapOn(tester, key('measure.share'));
    expect(phone.shared.keys, ['Example One-自启动关.jsonl']);
    expect(phone.shared.values.single, contains('"icon_shows":"dot"}\n'));
  });

  testWidgets('lets the tester choose the way', (tester) async {
    final kit = _kit(phoneSettings: '出厂');
    final push = kit.push as FakePush;
    push.problem.value = NoticeProblem.noService;
    await pumpPage(
      tester,
      newCore(
        const NoticeTest.prepared(),
        registered: const PushState(registered: false),
      ),
      _page(kit),
    );
    expect(find.byType(LinearProgressIndicator), findsNothing);
    await tapOn(tester, key('measure.way.ownConnection'));
    expect(push.ways.value.chosen, NoticeWay.ownConnection);
    push.problem.value = NoticeProblem.heldBack;
    await settle(tester);
    await tapOn(tester, key('measure.allow'));
    expect(push.askedToWorkAsleep, isTrue);
    // It works without, if perhaps late.
    await tapOn(tester, key('measure.start'));
    expect(
      core.diagnosticsApi.notices,
      isA<NoticeTest_Started>().having(
        (e) => e.way,
        'way',
        NoticeTestWay.ownConnection,
      ),
    );
  });

  testWidgets("leads to what the phone's maker has added", (tester) async {
    final kit = _kit();
    final push = kit.push as FakePush;
    await pumpPage(tester, newCore(const NoticeTest.prepared()), _page(kit));
    await tapOn(tester, key('measure.makersSettings'));
    expect(push.makersSettingsOpened, 1);
    push.ways.value = const NoticeWays(possible: [NoticeWay.google]);
    await settle(tester);
    expect(key('measure.makersSettings'), findsNothing);
  });

  testWidgets('does not start without a way', (tester) async {
    final kit = _kit(phoneSettings: '出厂');
    (kit.push as FakePush)
      ..ways.value = const NoticeWays(
        possible: [NoticeWay.google, NoticeWay.ownConnection],
        chosen: NoticeWay.ownConnection,
      )
      ..problem.value = NoticeProblem.notAllowed;
    await pumpPage(
      tester,
      newCore(
        const NoticeTest.prepared(),
        registered: const PushState(registered: false),
      ),
      _page(kit),
    );
    expect(find.textContaining('没有允许'), findsOneWidget);
    await tapOn(tester, key('measure.start'));
    expect(core.diagnosticsApi.notices, const NoticeTest.prepared());
    await tapOn(tester, key('measure.discard'));
    expect(core.diagnosticsApi.notices, const NoticeTest.none());
  });

  testWidgets('keeps the results when the server cannot be reached', (
    tester,
  ) async {
    final kit = _kit(phoneSettings: '出厂');
    await pumpPage(
      tester,
      newCore(_started(), arrived: _arrived(5)),
      _page(kit),
    );
    core.diagnosticsApi.refusal = MockErrors.offline;
    await tapOn(tester, key('measure.end'));
    expect(core.diagnosticsApi.notices, isA<NoticeTest_Started>());
    expect(find.textContaining('连不上 $_server'), findsOneWidget);
    expect(kit.log.files(), isEmpty);

    core.diagnosticsApi.refusal = null;
    await tapOn(tester, key('measure.end'));
    expect(core.diagnosticsApi.notices, const NoticeTest.none());
    expect(kit.log.files().single.count, 5);
  });

  testWidgets('asks before it throws results away', (tester) async {
    final kit = _kit(phoneSettings: '出厂');
    await pumpPage(
      tester,
      newCore(_started(), arrived: _arrived(5)),
      _page(kit),
    );
    await tapOn(tester, key('measure.discard'));
    await tapOn(tester, refuse);
    expect(core.diagnosticsApi.notices, isA<NoticeTest_Started>());
    await tapOn(tester, key('measure.discard'));
    await tapOn(tester, agree);
    expect(core.diagnosticsApi.notices, const NoticeTest.none());
    expect(kit.log.files(), isEmpty);
    expect(key('measure.prepare'), findsOneWidget);
  });

  testWidgets('says why a test cannot be made here', (tester) async {
    final kit = _kit(phoneSettings: '出厂');
    await pumpPage(tester, newCore(const NoticeTest.none()), _page(kit));
    for (final (refusal, words) in [
      (MockDiagnosticsErrors.accountInUse, '不是测试用的'),
      (MockErrors.offline, '连不上 $_server'),
    ]) {
      core.diagnosticsApi.refusal = refusal;
      await tapOn(tester, key('measure.prepare'));
      expect(find.textContaining(words), findsOneWidget);
    }
    core.diagnosticsApi.refusal = null;
    await tapOn(tester, key('measure.prepare'));
    core.diagnosticsApi.refusal = MockDiagnosticsErrors.nothingLater;
    await tapOn(tester, key('measure.start'));
    expect(find.textContaining('不能定时发消息'), findsOneWidget);
  });
}
