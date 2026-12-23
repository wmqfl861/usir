// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/measure/connection_page.dart';
import 'package:usir_app/features/measure/measure_kit.dart';

import '../../support/page_goldens.dart';
import '../messages/pages.dart';
import 'fakes.dart';

const _settings = MeasureSettings(
  server: 'https://test.usir.example',
  network: '移动-5G-广州',
);

MeasureKit _kit({FakePhone? phone}) =>
    newKit(phone: phone)..settings = _settings;

TaskProgress _rounds(int done) => TaskProgress(
  done: BigInt.from(done),
  total: BigInt.from(ConnectionPage.rounds),
  stage: 'stun_tcp',
);

void main() {
  setUpGoldens();

  // The core library of the page that a picture is about.
  late MockUsirApp core;
  MockUsirApp newCore() => core = MockUsirApp();

  /// Starts to measure, and gives the results of [rounds] rounds.
  Future<void> measure(WidgetTester tester, int rounds) async {
    await tapOn(tester, key('measure.start'));
    final task = core.diagnosticsApi.running!;
    for (var round = 1; round <= rounds; round++) {
      connectionRound(round).forEach(task.measured);
      task.report(_rounds(round));
    }
    await settle(tester);
  }

  pageGolden('connection', page: () => ConnectionPage(kit: _kit()));

  pageGolden(
    'connection_running',
    page: () => ConnectionPage(kit: _kit()),
    core: newCore,
    act: (tester) => measure(tester, 3),
  );

  pageGolden(
    'connection_done',
    page: () => ConnectionPage(kit: _kit()),
    core: newCore,
    size: const Size(360, 1500),
    act: (tester) async {
      await measure(tester, ConnectionPage.rounds);
      core.diagnosticsApi.running!.finish();
    },
  );

  pageGolden(
    'connection_wrong_address',
    page: () => ConnectionPage(kit: _kit()),
    act: (tester) async {
      await tester.enterText(key('measure.server'), 'http://10.0.0.1');
      await tapOn(tester, key('measure.start'));
    },
  );

  testWidgets('needs an address and a name for the network', (tester) async {
    await pumpPage(tester, newCore(), ConnectionPage(kit: newKit()));
    await tapOn(tester, key('measure.start'));
    await tester.enterText(key('measure.server'), 'https://test.usir.example');
    await settle(tester);
    await tapOn(tester, key('measure.start'));
    expect(core.diagnosticsApi.running, isNull);
    await tester.enterText(key('measure.network'), ' 电信-宽带-上海 ');
    await settle(tester);
    await tapOn(tester, key('measure.start'));
    expect(
      core.diagnosticsApi.running!.what,
      'https://test.usir.example, 10 rounds, every 30 s',
    );
  });

  testWidgets('writes each round down once the next one begins', (
    tester,
  ) async {
    final phone = FakePhone();
    final kit = _kit(phone: phone);
    await pumpPage(tester, newCore(), ConnectionPage(kit: kit));
    int written() => kit.log.file('移动-5G-广州')?.count ?? 0;
    final perRound = connectionRound(1).length;

    await measure(tester, 1);
    expect(phone.screenOn, isTrue);
    expect(written(), 0);
    connectionRound(2).forEach(core.diagnosticsApi.running!.measured);
    await settle(tester);
    expect(written(), perRound);
    core.diagnosticsApi.running!.finish();
    await settle(tester);
    expect(written(), 2 * perRound);
    expect(phone.screenOn, isFalse);
    expect(kit.log.read(kit.log.file('移动-5G-广州')!), [
      ...connectionRound(1),
      ...connectionRound(2),
    ]);

    await tapOn(tester, key('measure.share'));
    expect(phone.shared.keys, ['移动-5G-广州.jsonl']);

    // The next time goes into the same file.
    await measure(tester, 1);
    core.diagnosticsApi.running!.finish();
    await settle(tester);
    expect(written(), 3 * perRound);
  });

  testWidgets('keeps what it has when the user stops it', (tester) async {
    final kit = _kit();
    await pumpPage(tester, newCore(), ConnectionPage(kit: kit));
    await measure(tester, 2);
    await tapOn(tester, key('measure.stop'));
    expect(core.diagnosticsApi.running!.cancelRequested, isTrue);
    expect(key('measure.start'), findsOneWidget);
    expect(kit.log.files().single.count, 2 * connectionRound(1).length);
  });

  testWidgets('asks before the user leaves while it runs', (tester) async {
    final kit = _kit();
    await pumpPage(tester, newCore(), ConnectionPage(kit: kit));
    await measure(tester, 1);
    await goBack(tester);
    await tapOn(tester, refuse);
    expect(core.diagnosticsApi.running!.ended, isFalse);

    await goBack(tester);
    await tapOn(tester, agree);
    expect(core.diagnosticsApi.running!.cancelRequested, isTrue);
    expect(belowPage, findsOneWidget);
    expect(kit.log.files().single.count, connectionRound(1).length);
  });
}
