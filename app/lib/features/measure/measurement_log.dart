// SPDX-License-Identifier: AGPL-3.0-only

// The results of the measuring pages, kept on the phone until the tester
// hands them over.

import 'dart:convert';
import 'dart:io';

import '../../core_api/generated/api/diagnostics.dart';
import '../../platform/phone.dart';

/// The commit that the app was built from, for the results: the pipeline for
/// testers (`.github/workflows/measuring-app.yml`) passes it.
const measureBuild = String.fromEnvironment('USIR_MEASURE_BUILD');

/// A file with results, as `tests/e2e/wp1/mainland_probe.py report` reads
/// them: a JSON object on each line.
class ResultFile {
  const ResultFile({
    required this.path,
    required this.label,
    required this.changed,
    required this.count,
  });

  /// Where it is.
  final String path;

  /// What was measured, in the words of the tester: a network, or a phone.
  final String label;

  /// When the last result came in.
  final DateTime changed;

  /// How many results are in it.
  final int count;
}

/// The files with results: one for each label, in a directory of their own.
/// They are small, so nothing here waits for them.
class MeasurementLog {
  const MeasurementLog(this.directory);

  /// The directory; made when the first result comes in.
  final Directory directory;

  static const _extension = '.jsonl';

  /// Adds [results] to the file of [label], after a line about [phone] if the
  /// file is new. [inMainland] says that both phones of a direct connection
  /// were in mainland China: the report counts those by themselves too. [icon]
  /// is what the tester sees on the app's icon (`IconShows`).
  void add(
    String label,
    List<Measurement> results, {
    required PhoneModel phone,
    bool inMainland = false,
    String? icon,
  }) {
    if (results.isEmpty) return;
    final file = _file(label);
    directory.createSync(recursive: true);
    final lines = [
      if (!file.existsSync()) _phoneLine(label, results.first, phone, icon),
      for (final result in results)
        resultLine(label, result, inMainland: inMainland),
    ];
    file.writeAsStringSync(
      '${lines.join('\n')}\n',
      mode: FileMode.append,
      flush: true,
    );
  }

  /// Every file, the latest first.
  List<ResultFile> files() {
    if (!directory.existsSync()) return const [];
    return [
      for (final entry in directory.listSync())
        if (entry is File && entry.path.endsWith(_extension)) ?_look(entry),
    ]..sort((a, b) {
      final later = b.changed.compareTo(a.changed);
      return later != 0 ? later : a.path.compareTo(b.path);
    });
  }

  /// The file of [label], null when nothing was measured under it.
  ResultFile? file(String label) {
    final file = _file(label);
    return file.existsSync() ? _look(file) : null;
  }

  /// The results in [file].
  List<Measurement> read(ResultFile file) => [
    for (final line in File(file.path).readAsLinesSync())
      if (jsonDecode(line)
          case {
                'round': final int round,
                'step': final String step,
                'ms': final num ms,
                'ts': final int endedAtMs,
              } &&
              final Map<String, dynamic> result)
        Measurement(
          round: round,
          step: step,
          ms: ms.toDouble(),
          endedAtMs: endedAtMs,
          family: result['family'] as String?,
          error: result['error'] as String?,
        ),
  ];

  /// Deletes [file].
  void delete(ResultFile file) => File(file.path).deleteSync();

  File _file(String label) =>
      File('${directory.path}/${_fileName(label)}$_extension');

  static ResultFile? _look(File file) {
    final lines = file.readAsLinesSync();
    if (lines.isEmpty) return null;
    final first = jsonDecode(lines.first) as Map<String, dynamic>;
    return ResultFile(
      path: file.path,
      label: first['label'] as String,
      changed: file.lastModifiedSync(),
      count: lines.length - 1,
    );
  }

  /// What people type into a label, without what a file system does not take.
  static String _fileName(String label) =>
      label.replaceAll(RegExp(r'[/\\:*?"<>|\x00-\x1f]'), '_');

  /// The first line of a file. The report leaves out the step `phone`.
  static String _phoneLine(
    String label,
    Measurement first,
    PhoneModel phone,
    String? icon,
  ) => jsonEncode({
    'label': label,
    'round': 0,
    'step': 'phone',
    'ok': true,
    'ms': null,
    'ts': first.endedAtMs,
    'model': phone.model,
    'system': phone.system,
    'kernel': phone.kernel,
    'key_in_hardware': ?phone.keyInHardware,
    'icon_shows': ?icon,
    if (measureBuild.isNotEmpty) 'build': measureBuild,
  });
}

/// The line for [result], with the fields of issue #133. [inMainland] as for
/// [MeasurementLog.add].
String resultLine(
  String label,
  Measurement result, {
  bool inMainland = false,
}) => jsonEncode({
  'label': label,
  'round': result.round,
  'step': result.step,
  'ok': result.error == null,
  'ms': (result.ms * 10).round() / 10,
  'ts': result.endedAtMs,
  'family': ?result.family,
  'error': ?result.error,
  if (inMainland) 'mainland': true,
});

/// What the results of one step say together, in the numbers of the report.
class StepSummary {
  StepSummary._(this.step, this.family);

  /// The step.
  final String step;

  /// The kind of address, if the step runs once for each.
  final String? family;

  /// How often it ran.
  int attempts = 0;

  /// How long it took when it worked, in milliseconds, the shortest first.
  final List<double> times = [];

  /// How often it failed, by what went wrong.
  final Map<String, int> errors = {};

  /// The median, null when it never worked.
  double? get median => times.isEmpty
      ? null
      : (times[(times.length - 1) ~/ 2] + times[times.length ~/ 2]) / 2;

  /// What nine of ten stayed within.
  double? get ninetieth =>
      times.isEmpty ? null : times[(times.length * 0.9).ceil() - 1];

  /// One for each step in [results], in the order in which they first came.
  static List<StepSummary> of(Iterable<Measurement> results) {
    final steps = <(String, String?), StepSummary>{};
    for (final result in results) {
      final summary = steps.putIfAbsent((
        result.step,
        result.family,
      ), () => StepSummary._(result.step, result.family));
      summary.attempts++;
      if (result.error case final error?) {
        summary.errors[error] = (summary.errors[error] ?? 0) + 1;
      } else {
        summary.times.add(result.ms);
      }
    }
    for (final summary in steps.values) {
      summary.times.sort();
    }
    return [...steps.values];
  }
}

/// How often two phones connected, in the numbers of the report.
class DirectSummary {
  DirectSummary._();

  /// How fast a connection has to be there (R15-19).
  static const limit = Duration(seconds: 3);

  /// How many went from phone to phone.
  int direct = 0;

  /// How many went through a relay.
  int relayed = 0;

  /// How many of both came up within [limit].
  int inTime = 0;

  /// How many failed, by what went wrong.
  final Map<String, int> errors = {};

  /// All of them.
  int get attempts => direct + relayed + failed;

  /// How many failed.
  int get failed => errors.values.fold(0, (sum, count) => sum + count);

  /// What [results] say, null when they are about something else.
  static DirectSummary? of(Iterable<Measurement> results) {
    final summary = DirectSummary._();
    for (final result in results) {
      switch (result.step) {
        case 'p2p_direct':
          summary.direct++;
        case 'p2p_relayed':
          summary.relayed++;
        case 'p2p':
          final error = result.error ?? '';
          summary.errors[error] = (summary.errors[error] ?? 0) + 1;
          continue;
        default:
          continue;
      }
      if (result.ms <= limit.inMilliseconds) summary.inTime++;
    }
    return summary.attempts == 0 ? null : summary;
  }
}
