// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/diagnostics.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_diagnostics.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/measure/direct_page.dart';
import 'package:usir_app/features/measure/measure_kit.dart';

import '../../support/page_goldens.dart';
import '../messages/pages.dart';
import 'fakes.dart';

const _other = '@k2c4d6f8g1h3j5m7n9p2q4r6s8t1v3w5:chat.example.org';
const _here = '移动-5G-广州';
const _there = TestNetwork(name: '电信-宽带-上海', inMainland: true);

MeasureKit _kit({FakePhone? phone}) => newKit(phone: phone)
  ..settings = const MeasureSettings(
    serverName: 'chat.example.org',
    network: _here,
    inMainland: true,
  );

TaskProgress _progress(int done, {int? total}) => TaskProgress(
  done: BigInt.from(done),
  total: total == null ? null : BigInt.from(total),
  stage: 'p2p',
);

void main() {
  setUpGoldens();

  // The core library of the page that a picture or a test is about.
  late MockUsirApp core;
  MockUsirApp newCore({
    NoticeTest account = const NoticeTest.prepared(),
    TestNetwork? there = _there,
  }) => core = MockUsirApp(
    diagnostics: MockDiagnosticsApi()
      ..notices = account
      ..waiting.addAll({_other: ?there}),
  );

  Future<void> wait(WidgetTester tester) async {
    await tapOn(tester, key('measure.role.wait'));
    await tapOn(tester, key('measure.wait'));
  }

  /// Connects to the other phone, for the results of [rounds] rounds.
  Future<void> connect(WidgetTester tester, {int rounds = 0}) async {
    await tapOn(tester, key('measure.role.connect'));
    await typeInto(tester, key('measure.other'), ' $_other ');
    await tapOn(tester, key('measure.start'));
    final task = core.diagnosticsApi.running;
    for (var round = 1; round <= rounds; round++) {
      directRound(round).forEach(task!.measured);
      task.report(_progress(round, total: DirectPage.rounds));
    }
    await settle(tester);
  }

  pageGolden(
    'direct',
    page: () => DirectPage(kit: _kit()),
    core: () => newCore(account: const NoticeTest.none()),
  );

  pageGolden(
    'direct_waiting',
    page: () => DirectPage(kit: _kit()),
    core: newCore,
    size: const Size(360, 1000),
    act: (tester) async {
      await wait(tester);
      core.diagnosticsApi.running!.report(_progress(3));
    },
  );

  pageGolden(
    'direct_nobody_there',
    page: () => DirectPage(kit: _kit()),
    core: () => newCore(there: null),
    size: const Size(360, 1100),
    act: connect,
  );

  pageGolden(
    'direct_done',
    page: () => DirectPage(kit: _kit()),
    core: newCore,
    size: const Size(360, 1900),
    act: (tester) async {
      await connect(tester, rounds: DirectPage.rounds);
      core.diagnosticsApi.running!.finish();
    },
  );

  testWidgets('connects to the other phone and keeps the results', (
    tester,
  ) async {
    final phone = FakePhone();
    final kit = newKit(phone: phone);
    await pumpPage(
      tester,
      newCore(account: const NoticeTest.none()),
      DirectPage(kit: kit),
    );
    await typeInto(tester, key('measure.serverName'), 'chat.example.org');
    await tapOn(tester, key('measure.prepare'));

    // The report needs to know where the phones were.
    await typeInto(tester, key('measure.network'), ' $_here ');
    await connect(tester);
    expect(core.diagnosticsApi.running, isNull);
    await tapOn(tester, key('measure.mainland'));
    await tapOn(tester, key('measure.start'));
    final task = core.diagnosticsApi.running!;
    expect(task.what, '$_other, 20 rounds');
    directRound(1).forEach(task.measured);
    directRound(4).forEach(task.measured);
    task.finish();
    await settle(tester);

    final file = kit.log.files().single;
    expect(file.label, '$_here + 电信-宽带-上海');
    expect(kit.log.read(file), [...directRound(1), ...directRound(4)]);
    await tapOn(tester, key('measure.share'));
    final lines = LineSplitter.split(phone.shared.values.single).skip(1);
    expect(lines.map(jsonDecode), everyElement(containsPair('mainland', true)));

    // The next page knows what the tester has said.
    expect(kit.settings.network, _here);
    expect(kit.settings.inMainland, isTrue);
  });

  testWidgets('counts a phone elsewhere with the others', (tester) async {
    final kit = _kit();
    const there = TestNetwork(name: 'Free-FTTH-Paris', inMainland: false);
    await pumpPage(tester, newCore(there: there), DirectPage(kit: kit));
    await connect(tester, rounds: 1);
    core.diagnosticsApi.running!.finish();
    await settle(tester);
    final phone = kit.phone as FakePhone;
    await tapOn(tester, key('measure.share'));
    expect(phone.shared.values.single, isNot(contains('mainland')));
  });

  testWidgets('waits for other phones until the tester stops it', (
    tester,
  ) async {
    final phone = FakePhone();
    final kit = _kit(phone: phone);
    await pumpPage(tester, newCore(), DirectPage(kit: kit));
    await wait(tester);
    final task = core.diagnosticsApi.running!;
    expect(task.what, 'waits in $_here');
    expect(phone.screenOn, isTrue);
    expect(find.text('还没有连上过'), findsOneWidget);
    task.report(_progress(2));
    await settle(tester);
    expect(find.text('连上过 2 次'), findsOneWidget);

    await goBack(tester);
    expect(find.text('对方就连不上这台手机了。'), findsOneWidget);
    await tapOn(tester, refuse);
    await tapOn(tester, key('measure.stop'));
    expect(task.cancelRequested, isTrue);
    expect(phone.screenOn, isFalse);
    expect(key('measure.wait'), findsOneWidget);
    expect(kit.log.files(), isEmpty);
  });

  testWidgets('copies the account for the other tester', (tester) async {
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map<Object?, Object?>)['text'] as String?;
        }
        return null;
      },
    );
    await pumpPage(tester, newCore(), DirectPage(kit: _kit()));
    await tapOn(tester, key('measure.role.wait'));
    await tapOn(tester, find.text(MockDiagnosticsApi.accountId));
    expect(copied, MockDiagnosticsApi.accountId);
  });

  testWidgets('says what is wrong with the account of the other phone', (
    tester,
  ) async {
    await pumpPage(tester, newCore(), DirectPage(kit: _kit()));
    await tapOn(tester, key('measure.role.connect'));
    await typeInto(tester, key('measure.other'), 'chat.example.org');
    await tapOn(tester, key('measure.start'));
    expect(find.textContaining('这不是测试账号'), findsOneWidget);
    await typeInto(tester, key('measure.other'), '@k-nobody:chat.example.org');
    await tapOn(tester, key('measure.start'));
    expect(find.textContaining('没有回答'), findsOneWidget);
  });

  testWidgets('leaves the account to a test that goes on', (tester) async {
    await pumpPage(tester, newCore(), DirectPage(kit: _kit()));
    await tapOn(tester, key('measure.discard'));
    expect(core.diagnosticsApi.notices, const NoticeTest.none());
    expect(key('measure.prepare'), findsOneWidget);

    await pumpPage(
      tester,
      newCore(
        account: const NoticeTest.started(
          way: NoticeTestWay.google,
          messages: 48,
          untilMs: 0,
        ),
      ),
      DirectPage(kit: _kit()),
    );
    expect(key('measure.role.wait'), findsOneWidget);
    expect(key('measure.discard'), findsNothing);
  });
}
