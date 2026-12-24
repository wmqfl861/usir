// SPDX-License-Identifier: AGPL-3.0-only

// DiagnosticsApi against the core library built for this machine
// (`cargo build -p usir-ffi` in core/ first): how the results of a measurement
// arrive, and how it ends. What the steps measure has tests of its own in
// core/usir-measure/.
@Tags(['host-core'])
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/diagnostics.dart';
import 'package:usir_app/core_api/generated/api/error.dart';

import '../support/core_harness.dart';

const _wait = Duration(seconds: 10);

Matcher _fails(ErrorKind kind, [String? code]) => throwsA(
  isA<UsirError>()
      .having((e) => e.kind, 'kind', kind)
      .having((e) => e.code, 'code', code ?? anything),
);

void main() {
  setUpAll(loadHostCore);

  late DiagnosticsApi api;
  setUp(() async {
    final dir = await Directory.systemTemp.createTemp('usir-host-core-');
    addTearDown(() => dir.delete(recursive: true));
    final core = await UsirApp.open(
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh-Hans'),
      host: HostServices(
        dataDir: dir.path,
        cacheDir: dir.path,
        foreground: true,
        network: NetworkKind.unknown,
      ),
    );
    addTearDown(core.dispose);
    api = core.diagnostics();
  });

  /// The address of a port where nobody listens.
  Future<String> nobody() async {
    final socket = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final port = socket.port;
    await socket.close();
    return 'https://localhost:$port';
  }

  test('a connection that fails is a result, not an error', () async {
    final task = await api.measureConnection(
      server: await nobody(),
      rounds: 2,
      gapS: 0,
    );
    final results = task.results().toList();
    final progress = task.progress().toList();
    await task.wait().timeout(_wait);

    final all = await results.timeout(_wait);
    for (final round in [1, 2]) {
      final steps = all.where((result) => result.round == round).toList();
      expect(steps.first.step, 'dns');
      expect(steps.first.error, isNull);
      final connecting = steps.singleWhere(
        (result) => result.step == 'tcp' && result.family == 'ipv4',
      );
      expect(connecting.error, 'refused');
      expect(connecting.ms, isNonNegative);
      expect(connecting.endedAtMs, greaterThan(1700000000000));
      // Without a connection there is nothing more to ask.
      expect(steps.where((result) => result.step == 'tls'), isEmpty);
    }
    final last = (await progress.timeout(_wait)).last;
    expect(last.done, BigInt.one);
    expect(last.total, BigInt.two);
    // Whoever comes later still gets all of them.
    expect(await task.results().toList().timeout(_wait), all);
  });

  test('one measurement at a time, until it is cancelled', () async {
    final server = await nobody();
    final task = await api.measureConnection(
      server: server,
      rounds: 2,
      gapS: 3600,
    );
    final results = task.results().toList();
    await expectLater(
      api.measureConnection(server: server, rounds: 1, gapS: 0),
      _fails(ErrorKind.conflict, 'USIR_DIAGNOSTICS_BUSY'),
    );
    await task.cancel();
    await expectLater(
      task.wait().timeout(_wait),
      _fails(ErrorKind.cancelled, 'USIR_CLIENT_CANCELLED'),
    );
    await results.timeout(_wait);
    final next = await api.measureConnection(
      server: server,
      rounds: 1,
      gapS: 0,
    );
    await next.wait().timeout(_wait);
  });

  test('only an https address with a name is measured', () async {
    for (final server in ['http://localhost', 'https://127.0.0.1', 'usir']) {
      await expectLater(
        api.measureConnection(server: server, rounds: 1, gapS: 0),
        _fails(ErrorKind.invalidInput),
      );
    }
  });

  test('two phones need the account for the tests', () async {
    const network = TestNetwork(name: '移动-5G-广州', inMainland: true);
    const other = '@other:usir.test';
    expect(await api.testAccount(), isNull);
    for (final start in [
      () => api.waitForPhones(network: network),
      () => api.meetPhone(userId: other),
      () => api.measureDirect(userId: other, rounds: 1),
    ]) {
      await expectLater(
        start(),
        _fails(ErrorKind.unauthorized, 'USIR_CLIENT_NO_SESSION'),
      );
    }
  });

  test('an archive is measured only after the app has started again', () async {
    expect(await api.archiveMeasurement(), ArchiveMeasurement.none);
    await expectLater(api.measureArchive(), _fails(ErrorKind.notFound));

    final task = await api.fillArchive(messages: 1000);
    final progress = task.progress().toList();
    await task.wait().timeout(_wait);
    expect((await progress.timeout(_wait)).last.done, BigInt.from(1000));
    expect(await api.archiveMeasurement(), ArchiveMeasurement.restartNeeded);
    await expectLater(
      api.measureArchive(),
      _fails(ErrorKind.conflict, 'USIR_DIAGNOSTICS_RESTART_NEEDED'),
    );

    await api.discardArchive();
    expect(await api.archiveMeasurement(), ArchiveMeasurement.none);
  });
}
