// SPDX-License-Identifier: AGPL-3.0-only

// The files of the measuring pages: `tests/e2e/wp1/mainland_probe.py report`
// reads them together with what computers measured, so the lines have to look
// the same.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/diagnostics.dart';
import 'package:usir_app/features/measure/measurement_log.dart';
import 'package:usir_app/platform/phone.dart';

const _phone = PhoneModel(
  model: 'Example One',
  system: 'Android 14 (UKQ1.230917.001)',
  kernel: '5.15.123-android13',
);
const _network = '移动-5G-广州';
const _results = [
  Measurement(round: 1, step: 'dns', ms: 12.345, endedAtMs: 1782916200000),
  Measurement(
    round: 1,
    step: 'tcp',
    ms: 40,
    endedAtMs: 1782916200040,
    family: 'ipv4',
  ),
  Measurement(
    round: 1,
    step: 'tls',
    ms: 10000.04,
    endedAtMs: 1782916210040,
    family: 'ipv4',
    error: 'timeout',
  ),
];

void main() {
  late MeasurementLog log;
  setUp(() {
    final directory = Directory.systemTemp.createTempSync('usir-log-');
    addTearDown(() => directory.deleteSync(recursive: true));
    log = MeasurementLog(Directory('${directory.path}/measurements'));
  });

  test('says which connections were made in mainland China', () {
    final line = resultLine('a + b', _results.first, inMainland: true);
    expect(
      line,
      '{"label":"a + b","round":1,"step":"dns","ok":true,"ms":12.3,'
      '"ts":1782916200000,"mainland":true}',
    );
  });

  test('counts how two phones connected', () {
    expect(DirectSummary.of(_results), isNull);
    Measurement one(String step, double ms, [String? error]) =>
        Measurement(round: 1, step: step, ms: ms, endedAtMs: 0, error: error);
    final summary = DirectSummary.of([
      one('p2p_answer', 200),
      one('p2p_direct', 900),
      one('p2p_direct_rtt', 40),
      one('p2p_direct', 3000),
      one('p2p_relayed', 3001),
      one('p2p', 30000, 'USIR_CLIENT_TIMEOUT'),
    ])!;
    expect((summary.direct, summary.relayed, summary.failed), (2, 1, 1));
    expect((summary.inTime, summary.attempts), (2, 4));
  });

  test('says where the phone keeps the key, if the phone does', () {
    Object? key(bool? inHardware) {
      final label = 'phone $inHardware';
      final phone = PhoneModel(
        model: _phone.model,
        system: _phone.system,
        kernel: _phone.kernel,
        keyInHardware: inHardware,
      );
      log.add(label, _results, phone: phone);
      final file = File(log.file(label)!.path);
      final first = jsonDecode(file.readAsLinesSync().first) as Map;
      return first.containsKey('key_in_hardware')
          ? first['key_in_hardware']
          : 'nothing';
    }

    expect([key(true), key(false), key(null)], [true, false, 'nothing']);
  });

  test('writes the lines that the report reads', () {
    log
      ..add(_network, _results.sublist(0, 1), phone: _phone)
      ..add(_network, _results.sublist(1), phone: _phone);
    final lines = File('${log.directory.path}/移动-5G-广州.jsonl')
        .readAsLinesSync();
    expect(lines, [
      '{"label":"移动-5G-广州","round":0,"step":"phone","ok":true,"ms":null,'
          '"ts":1782916200000,"model":"Example One",'
          '"system":"Android 14 (UKQ1.230917.001)",'
          '"kernel":"5.15.123-android13"}',
      '{"label":"移动-5G-广州","round":1,"step":"dns","ok":true,"ms":12.3,'
          '"ts":1782916200000}',
      '{"label":"移动-5G-广州","round":1,"step":"tcp","ok":true,"ms":40.0,'
          '"ts":1782916200040,"family":"ipv4"}',
      '{"label":"移动-5G-广州","round":1,"step":"tls","ok":false,"ms":10000.0,'
          '"ts":1782916210040,"family":"ipv4","error":"timeout"}',
    ]);
  });

  test('finds the files again, the latest first', () {
    expect(log.files(), isEmpty);
    expect(log.file(_network), isNull);
    log
      ..add(_network, _results, phone: _phone)
      ..add('家里/宽带: "上海"', _results.sublist(0, 1), phone: _phone);
    File(log.file(_network)!.path)
        .setLastModifiedSync(DateTime.utc(2026, 7, 1, 6, 30));

    final [home, network] = log.files();
    // The name of the file leaves out what a file system does not take.
    expect(home.label, '家里/宽带: "上海"');
    expect(home.path, endsWith('/家里_宽带_ _上海_.jsonl'));
    expect(home.count, 1);
    expect(network.count, 3);
    expect(network.changed.toUtc(), DateTime.utc(2026, 7, 1, 6, 30));

    final read = log.read(network);
    expect(read.map((result) => result.step), ['dns', 'tcp', 'tls']);
    expect(read.last.error, 'timeout');
    log.delete(network);
    expect(log.files().map((file) => file.label), [home.label]);
  });

  test('sums up as the report does', () {
    // 10, 20, ... 100 ms, not in order, and two that failed.
    final results = [
      for (final ms in [70, 20, 90, 40, 100, 10, 60, 30, 80, 50])
        Measurement(
          round: 1,
          step: 'tcp',
          ms: ms.toDouble(),
          endedAtMs: 1782916200000,
          family: 'ipv6',
        ),
      for (final error in ['reset', 'reset'])
        Measurement(
          round: 1,
          step: 'tcp',
          ms: 5,
          endedAtMs: 1782916200000,
          family: 'ipv6',
          error: error,
        ),
      _results.first,
    ];
    final [connecting, lookup] = StepSummary.of(results);
    expect((connecting.step, connecting.family), ('tcp', 'ipv6'));
    expect(connecting.attempts, 12);
    expect(connecting.median, 55);
    expect(connecting.ninetieth, 90);
    expect(connecting.errors, {'reset': 2});
    expect(lookup.median, 12.345);
    expect(StepSummary.of(const []), isEmpty);
  });

  test('says nothing about who measured', () {
    log.add(_network, _results, phone: _phone);
    final keys = {
      for (final line in File(log.file(_network)!.path).readAsLinesSync())
        ...(jsonDecode(line) as Map<String, dynamic>).keys,
    };
    expect(keys, {
      ...['label', 'round', 'step', 'ok', 'ms', 'ts', 'family', 'error'],
      ...['model', 'system', 'kernel'],
    });
  });
}
