// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/diagnostics.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_diagnostics.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/measure/archive_page.dart';

import '../../support/page_goldens.dart';
import '../messages/pages.dart';
import 'fakes.dart';

const _label = 'Example One-1000000';

void main() {
  setUpGoldens();

  // The core library of the page that a picture is about.
  late MockUsirApp core;
  MockUsirApp newCore(ArchiveMeasurement archive) =>
      core = MockUsirApp(diagnostics: MockDiagnosticsApi()..archive = archive);

  pageGolden('archive', page: () => ArchivePage(kit: newKit()));

  pageGolden(
    'archive_filling',
    page: () => ArchivePage(kit: newKit()),
    core: () => newCore(ArchiveMeasurement.none),
    act: (tester) async {
      await tapOn(tester, key('measure.start'));
      core.diagnosticsApi.running!.report(
        TaskProgress(
          done: BigInt.from(320000),
          total: BigInt.from(1000000),
          stage: 'fill',
        ),
      );
    },
  );

  pageGolden(
    'archive_restart',
    page: () => ArchivePage(kit: newKit()),
    core: () => newCore(ArchiveMeasurement.restartNeeded),
  );

  pageGolden(
    'archive_ready',
    page: () => ArchivePage(kit: newKit()),
    core: () => newCore(ArchiveMeasurement.ready),
  );

  pageGolden(
    'archive_done',
    page: () {
      final kit = newKit()..startedIn = const Duration(milliseconds: 640);
      written(kit, _label, filledArchive());
      return ArchivePage(kit: kit..settings = kit.settings.withArchive(_label));
    },
    core: () => newCore(ArchiveMeasurement.ready),
    size: const Size(360, 1720),
    act: (tester) async {
      await tapOn(tester, key('measure.continue'));
      lookedAtArchive().forEach(core.diagnosticsApi.running!.measured);
      core.diagnosticsApi.running!.finish();
    },
  );

  testWidgets('measures both halves into one file', (tester) async {
    final phone = FakePhone();
    final kit = newKit(phone: phone);
    await pumpPage(
      tester,
      newCore(ArchiveMeasurement.none),
      ArchivePage(kit: kit),
    );
    await tapOn(tester, key('measure.tenth'));
    await tapOn(tester, key('measure.start'));
    final filling = core.diagnosticsApi.running!;
    expect(filling.what, '100000 messages');
    expect(phone.screenOn, isTrue);
    filledArchive().forEach(filling.measured);
    filling.finish();
    await settle(tester);
    expect(phone.screenOn, isFalse);
    expect(key('measure.continue'), findsNothing);

    // The app starts again.
    kit.startedIn = const Duration(milliseconds: 640);
    await pumpPage(
      tester,
      newCore(ArchiveMeasurement.ready),
      ArchivePage(kit: kit),
    );
    await tapOn(tester, key('measure.continue'));
    final looking = core.diagnosticsApi.running!;
    looking.report(TaskProgress(done: BigInt.one, stage: 'archive_open'));
    await settle(tester);
    expect(find.text('打开聊天记录'), findsOneWidget);
    lookedAtArchive().forEach(looking.measured);
    looking.finish();
    await settle(tester);

    final file = kit.log.files().single;
    expect(file.label, 'Example One-100000');
    expect(kit.log.read(file), [
      ...filledArchive(),
      isA<Measurement>()
          .having((e) => e.step, 'step', 'app_start')
          .having((e) => e.ms, 'ms', 640),
      ...lookedAtArchive(),
    ]);
    expect(kit.settings.archive, isNull);
    // The page is ready for the next archive.
    expect(key('measure.start'), findsOneWidget);
    await tapOn(tester, key('measure.share'));
    expect(phone.shared.keys, ['Example One-100000.jsonl']);
  });

  testWidgets('says why it ended, and keeps what it has', (tester) async {
    final kit = newKit();
    await pumpPage(
      tester,
      newCore(ArchiveMeasurement.none),
      ArchivePage(kit: kit),
    );
    await tapOn(tester, key('measure.start'));
    core.diagnosticsApi.running!
      ..measured(measured('archive_fill', 1))
      ..finish(MockErrors.storageFull);
    await settle(tester);
    expect(find.textContaining('空间'), findsWidgets);
    expect(key('measure.start'), findsOneWidget);
    expect(kit.log.files().single.count, 1);
  });

  testWidgets('deletes an archive that nobody wants to measure', (
    tester,
  ) async {
    await pumpPage(
      tester,
      newCore(ArchiveMeasurement.ready),
      ArchivePage(kit: newKit()),
    );
    await tapOn(tester, key('measure.discard'));
    expect(core.diagnosticsApi.archive, ArchiveMeasurement.none);
    expect(key('measure.start'), findsOneWidget);
  });
}
