// SPDX-License-Identifier: AGPL-3.0-only

// The measuring app on the Android emulator and the iOS simulator: it opens,
// the phone names itself, and both measurements of the core library run to
// their end there: a small archive with a key from the phone's secret store,
// and the way to a server that does not exist. The times are not looked at.
//
//   flutter test integration_test/measure_test.dart -d <device>

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show Key, debugPrint;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/generated/api/diagnostics.dart';
import 'package:usir_app/features/measure/measure_page.dart';
import 'package:usir_app/main_measure.dart' as measure;
import 'package:usir_app/platform/phone.dart';
import 'package:usir_app/shell/core_scope.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('measures on this phone', (tester) async {
    await measure.main();
    final page = find.byType(MeasurePage);
    for (var i = 0; i < 300 && page.evaluate().isEmpty; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(find.byKey(const Key('measure.archive')), findsOneWidget);

    const phone = Phone();
    final model = await phone.model();
    expect([model.model, model.system, model.kernel], everyElement(isNotEmpty));
    // An emulator can say either.
    expect(model.keyInHardware, Platform.isAndroid ? isNotNull : isNull);
    debugPrint('the key is in hardware: ${model.keyInHardware}');
    if (Platform.isAndroid) await _triesNumber();
    final sinceStart = await phone.sinceStart();
    expect(sinceStart, greaterThan(Duration.zero));
    expect(sinceStart, lessThan(const Duration(hours: 1)));

    final diagnostics = CoreScope.of(tester.element(page)).diagnostics();
    final filled = await _results(diagnostics.fillArchive(messages: 2000));
    expect(filled.map((result) => result.step), contains('archive_fill'));
    expect(filled.map((result) => result.error), everyElement(isNull));
    expect(
      await diagnostics.archiveMeasurement(),
      ArchiveMeasurement.restartNeeded,
    );
    await diagnostics.discardArchive();
    expect(await diagnostics.archiveMeasurement(), ArchiveMeasurement.none);

    final nowhere = await _results(
      diagnostics.measureConnection(
        server: 'https://nowhere.invalid',
        rounds: 1,
        gapS: 0,
      ),
    );
    expect(nowhere.map((result) => result.error), everyElement('dns'));
  });
}

/// The notice about the number on the icon comes and goes. An emulator shows
/// no number, and Android 13 and newer no notice before the user allows it.
Future<void> _triesNumber() async {
  const system = MethodChannel('org.usir.app/push');
  Future<int> shown() async =>
      (await system.invokeMapMethod<String, String>('shown'))!.length;
  final allowed = (await system.invokeMethod<bool>('allowed'))!;
  await system.invokeMethod<void>('tryNumber', 3);
  // The system takes a moment.
  for (var i = 0; i < 50 && allowed && await shown() == 0; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
  expect(await shown(), allowed ? 1 : 0);
  debugPrint('the notice for the icon was there: $allowed');
  await system.invokeMethod<void>('tryNumber', 0);
  for (var i = 0; i < 50 && await shown() > 0; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
  expect(await shown(), 0);
}

/// The results of a measurement that runs to its end.
Future<List<Measurement>> _results(Future<MeasurementTask> starting) async {
  final task = await starting;
  final results = task.results().toList();
  await task.wait();
  return results;
}
