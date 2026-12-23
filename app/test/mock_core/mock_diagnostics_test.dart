// SPDX-License-Identifier: AGPL-3.0-only

// The mock of DiagnosticsApi follows core/usir-ffi/src/api/diagnostics.rs:
// one measurement at a time, and an archive that is measured in the next
// start of the app.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/diagnostics.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_diagnostics.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';

const _lookup = Measurement(
  round: 1,
  step: 'dns',
  ms: 12,
  endedAtMs: 1782916200000,
);
const _refused = Measurement(
  round: 1,
  step: 'tcp',
  ms: 3,
  endedAtMs: 1782916200012,
  family: 'ipv4',
  error: 'refused',
);

Matcher _fails(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

final _isBusy = _fails('USIR_DIAGNOSTICS_BUSY', ErrorKind.conflict);

void main() {
  test('a measurement gives its results one by one', () async {
    final api = MockDiagnosticsApi();
    final task = await api.measureConnection(
      server: 'https://usir.test',
      rounds: 10,
      gapS: 30,
    );
    final running = api.running!;
    expect(running.what, 'https://usir.test, 10 rounds, every 30 s');

    running.measured(_lookup);
    final heard = task.results().toList();
    running
      ..report(TaskProgress(done: BigInt.zero, stage: 'dns'))
      ..measured(_refused)
      ..finish();
    await task.wait();
    expect(await heard, [_lookup, _refused]);
    expect(running.ended, isTrue);
    // They stay available after the end.
    expect(await task.results().toList(), [_lookup, _refused]);
  });

  test('an address without https is refused', () async {
    final api = MockDiagnosticsApi();
    for (final server in ['http://usir.test', 'usir.test', 'https://', '']) {
      await expectLater(
        api.measureConnection(server: server, rounds: 1, gapS: 0),
        _fails('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
      );
    }
  });

  test('only one measurement runs at a time', () async {
    final api = MockDiagnosticsApi();
    final task = await api.measureConnection(
      server: 'https://usir.test',
      rounds: 1,
      gapS: 0,
    );
    await expectLater(api.fillArchive(messages: 1000), _isBusy);
    await expectLater(api.discardArchive(), _isBusy);
    await task.cancel();
    expect(api.running!.cancelRequested, isTrue);
    await expectLater(
      task.wait(),
      _fails('USIR_CLIENT_CANCELLED', ErrorKind.cancelled),
    );
    await api.fillArchive(messages: 1000);
  });

  test('an archive is measured in the next start of the app', () async {
    final api = MockDiagnosticsApi();
    await expectLater(
      api.measureArchive(),
      _fails('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    final filling = await api.fillArchive(messages: 1000);
    api.running!.finish();
    await filling.wait();
    expect(await api.archiveMeasurement(), ArchiveMeasurement.restartNeeded);
    await expectLater(
      api.measureArchive(),
      _fails('USIR_DIAGNOSTICS_RESTART_NEEDED', ErrorKind.conflict),
    );

    // The user closed the app and opened it again.
    api.archive = ArchiveMeasurement.ready;
    final looking = await api.measureArchive();
    api.running!.finish();
    await looking.wait();
    expect(await api.archiveMeasurement(), ArchiveMeasurement.none);
  });

  test('nothing is left of an archive that was not finished', () async {
    final api = MockDiagnosticsApi();
    final filling = await api.fillArchive(messages: 1000);
    api.running!.finish(MockErrors.storageFull);
    await expectLater(filling.wait(), throwsA(MockErrors.storageFull));
    expect(await api.archiveMeasurement(), ArchiveMeasurement.none);

    api.archive = ArchiveMeasurement.ready;
    await api.discardArchive();
    expect(await api.archiveMeasurement(), ArchiveMeasurement.none);
  });
}
