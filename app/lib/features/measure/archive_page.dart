// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/diagnostics.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/measure_localizations.dart';
import 'measure_kit.dart';
import 'measurement_log.dart';
import 'measurement_run.dart';
import 'measuring.dart';
import 'step_rows.dart';

/// Measures how fast the archive is on this phone, in two halves with a new
/// start of the app in between (`core/usir-measure/src/archive.rs`).
class ArchivePage extends StatefulWidget {
  const ArchivePage({super.key, required this.kit});

  /// What the pages work with.
  final MeasureKit kit;

  /// The sizes of an archive, in messages.
  static const million = 1000000;
  static const tenth = 100000;

  @override
  State<ArchivePage> createState() => _ArchivePageState();
}

class _ArchivePageState extends State<ArchivePage> {
  final _reading = UserAction();
  final _measuring = UserAction();
  late final _run = MeasurementRun(
    log: widget.kit.log,
    phone: widget.kit.phone,
  );

  ArchiveMeasurement? _state;
  int _messages = ArchivePage.million;

  /// The file and what it says, once both halves are done.
  ResultFile? _file;
  List<Measurement> _results = const [];

  late DiagnosticsApi _diagnostics;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _diagnostics = CoreScope.of(context).diagnostics();
    if (_state == null) _read();
  }

  Future<void> _read() => _reading.run(() async {
    _state = await _diagnostics.archiveMeasurement();
  });

  @override
  void dispose() {
    _run.dispose();
    _reading.dispose();
    _measuring.dispose();
    super.dispose();
  }

  Future<void> _fill() async {
    final kit = widget.kit;
    final messages = _messages;
    _file = null;
    await _measuring.run(() async {
      final phone = await kit.phone.model();
      final label = '${phone.model}-$messages';
      kit.settings = kit.settings.withArchive(label);
      await _run.run(label, () => _diagnostics.fillArchive(messages: messages));
    });
    await _read();
  }

  Future<void> _look() async {
    final kit = widget.kit;
    await _measuring.run(() async {
      final phone = await kit.phone.model();
      final label = kit.settings.archive ?? phone.model;
      if (kit.startedIn case final startedIn?) {
        kit.log.add(label, [_started(startedIn)], phone: phone);
      }
      try {
        await _run.run(label, _diagnostics.measureArchive);
      } finally {
        kit.settings = kit.settings.withArchive(null);
        _file = kit.log.file(label);
        if (_file case final file?) _results = kit.log.read(file);
      }
    });
    await _read();
  }

  /// The start of the app, as a step before the ones of the core library.
  static Measurement _started(Duration startedIn) => Measurement(
    round: 1,
    step: 'app_start',
    ms: startedIn.inMilliseconds.toDouble(),
    endedAtMs: clock.now().millisecondsSinceEpoch,
  );

  Future<void> _discard() async {
    await _measuring.run(_diagnostics.discardArchive);
    await _read();
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    return LeavingStops(
      run: _run,
      means: texts.measureLeaveArchive,
      child: ListenableBuilder(
        listenable: Listenable.merge([_run, _reading, _measuring]),
        builder: (context, _) => switch ((_state, _reading.error)) {
          (null, null) => UsirPage.custom(
            title: texts.measureArchive,
            body: const PageLoading(),
          ),
          (null, final error?) => UsirPage.custom(
            title: texts.measureArchive,
            body: PageError(error: error, onRetry: _read),
          ),
          (final state?, _) => UsirPage(
            title: texts.measureArchive,
            children: [
              NoticeCard(text: texts.measureArchiveHow),
              if (_measuring.error != null)
                ActionError(action: _measuring, describe: measureErrorText),
              if (_run.running)
                ..._running(texts)
              else
                ...switch (state) {
                  ArchiveMeasurement.none => _sizes(texts),
                  ArchiveMeasurement.restartNeeded => [
                    NoticeCard(tone: Tone.warning, text: texts.measureRestart),
                    _discardButton(texts),
                  ],
                  ArchiveMeasurement.ready => [
                    NoticeCard(text: texts.measureReady),
                    UsirButton(
                      key: const Key('measure.continue'),
                      label: texts.measureContinue,
                      busy: _measuring.running,
                      onPressed: _look,
                    ),
                    _discardButton(texts),
                  ],
                },
              if (!_measuring.running && _file != null) ...[
                SavedNotice(onShare: () => widget.kit.share(_file!)),
                StepRows(results: _results),
              ],
            ],
          ),
        },
      ),
    );
  }

  List<Widget> _sizes(MeasureLocalizations texts) => [
    Section(
      title: texts.measureArchiveSize,
      footer: texts.measurePlug,
      children: [
        ChoiceRow(
          key: const Key('measure.million'),
          title: texts.measureArchiveMillion,
          subtitle: texts.measureArchiveMillionAbout,
          selected: _messages == ArchivePage.million,
          onTap: () => setState(() => _messages = ArchivePage.million),
        ),
        ChoiceRow(
          key: const Key('measure.tenth'),
          title: texts.measureArchiveTenth,
          subtitle: texts.measureArchiveTenthAbout,
          selected: _messages == ArchivePage.tenth,
          onTap: () => setState(() => _messages = ArchivePage.tenth),
        ),
      ],
    ),
    UsirButton(
      key: const Key('measure.start'),
      label: texts.measureStart,
      busy: _measuring.running,
      onPressed: _fill,
    ),
  ];

  List<Widget> _running(MeasureLocalizations texts) {
    final progress = _run.progress;
    final total = progress?.total;
    final number = NumberFormat.decimalPattern(
      Localizations.localeOf(context).languageCode,
    );
    return [
      if (progress != null && total != null)
        ProgressLine(
          label: texts.measureFilling,
          value: progress.done.toDouble() / total.toDouble(),
          detail: texts.measureFilled(
            number.format(progress.done.toInt()),
            number.format(total.toInt()),
          ),
        )
      else
        ProgressLine(
          label: texts.measureRunning,
          detail: progress == null ? null : stepName(texts, progress.stage),
        ),
      StopButton(run: _run),
    ];
  }

  Widget _discardButton(MeasureLocalizations texts) => UsirButton(
    key: const Key('measure.discard'),
    label: texts.measureDiscard,
    rank: ButtonRank.plain,
    danger: true,
    onPressed: _measuring.running ? null : _discard,
  );
}
