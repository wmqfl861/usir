// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/diagnostics.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/task.dart';
import '../../platform/phone.dart';
import '../common/error_text.dart';
import 'measurement_log.dart';

/// A measurement on its way: starts it, keeps the screen on, collects the
/// results and writes them into the log.
class MeasurementRun extends ChangeNotifier {
  MeasurementRun({required this.log, required this.phone});

  /// Where the results go.
  final MeasurementLog log;

  /// The phone that is measured.
  final Phone phone;

  /// The results of the last measurement, also while it runs.
  final List<Measurement> results = [];

  /// How far it is.
  TaskProgress? progress;

  MeasurementTask? _task;
  var _written = 0;
  var _inMainland = false;
  bool _disposed = false;

  /// Whether it is running.
  bool get running => _task != null;

  /// Runs what [start] starts, and completes when it has ended and the
  /// results are in the file of [label], those from before an error too.
  /// [inMainland] as for [MeasurementLog.add].
  Future<void> run(
    String label,
    Future<MeasurementTask> Function() start, {
    bool inMainland = false,
  }) async {
    final model = await phone.model();
    final task = await start();
    results.clear();
    progress = null;
    _written = 0;
    _inMainland = inMainland;
    _task = task;
    _changed();
    await phone.keepScreenOn(on: true);
    final last = Completer<void>();
    task.results().listen((result) {
      // A round is safe once the next one begins, even if the app is stopped.
      if (results.isNotEmpty && results.last.round != result.round) {
        _write(label, model);
      }
      results.add(result);
      _changed();
    }, onDone: last.complete);
    final watching = task.progress().listen((now) {
      progress = now;
      _changed();
    });
    try {
      await task.wait();
    } finally {
      await last.future;
      unawaited(watching.cancel());
      await phone.keepScreenOn(on: false);
      _task = null;
      _changed();
      _write(label, model);
    }
  }

  /// Asks it to stop.
  Future<void> stop() async => _task?.cancel();

  /// Writes what is not in the file yet.
  void _write(String label, PhoneModel model) {
    final more = results.sublist(_written);
    try {
      log.add(label, more, phone: model, inMainland: _inMainland);
      _written = results.length;
    } on FileSystemException {
      // A few kilobytes fail for one reason only.
      throw const UsirError(
        kind: ErrorKind.conflict,
        code: CoreErrorCodes.archiveStorageFull,
        message: 'the results cannot be written',
      );
    }
  }

  void _changed() {
    // The page may be gone by the time the measurement ends.
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    stop();
    super.dispose();
  }
}
