// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import 'l10n/measure_localizations.dart';
import 'measure_kit.dart';
import 'measurement_run.dart';
import 'measuring.dart';
import 'step_rows.dart';

/// The server that the measuring app is for; builds for testers pass it with
/// `--dart-define=USIR_MEASURE_SERVER=https://...`.
const measureServer = String.fromEnvironment('USIR_MEASURE_SERVER');

/// Measures the way from the phone's network to a server, as
/// `tests/e2e/wp1/mainland_probe.py` does on a computer.
class ConnectionPage extends StatefulWidget {
  const ConnectionPage({super.key, required this.kit});

  /// What the pages work with.
  final MeasureKit kit;

  /// How many rounds there are, and how far apart they begin: as the script
  /// does it.
  static const rounds = 10;
  static const gap = Duration(seconds: 30);

  @override
  State<ConnectionPage> createState() => _ConnectionPageState();
}

class _ConnectionPageState extends State<ConnectionPage> {
  late final _server = TextEditingController(
    text: widget.kit.settings.server ?? measureServer,
  );
  late final _network = TextEditingController(
    text: widget.kit.settings.network,
  );
  final _measuring = UserAction();
  late final _run = MeasurementRun(
    log: widget.kit.log,
    phone: widget.kit.phone,
  );

  /// What the results belong to, once there are some.
  String? _measured;

  @override
  void dispose() {
    _server.dispose();
    _network.dispose();
    _run.dispose();
    _measuring.dispose();
    super.dispose();
  }

  bool get _ready =>
      _server.text.trim().isNotEmpty && _network.text.trim().isNotEmpty;

  Future<void> _start() async {
    FocusScope.of(context).unfocus();
    final diagnostics = CoreScope.of(context).diagnostics();
    final kit = widget.kit;
    final server = _server.text.trim();
    final network = _network.text.trim();
    await _measuring.run(() async {
      kit.settings = kit.settings.copyWith(server: server, network: network);
      _measured = network;
      await _run.run(
        network,
        () => diagnostics.measureConnection(
          server: server,
          rounds: ConnectionPage.rounds,
          gapS: ConnectionPage.gap.inSeconds,
        ),
      );
    });
  }

  Future<void> _share() async {
    final file = widget.kit.log.file(_measured!);
    if (file != null) await widget.kit.share(file);
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    return LeavingStops(
      run: _run,
      means: texts.measureLeaveConnection,
      child: ListenableBuilder(
        listenable: Listenable.merge([_run, _measuring, _server, _network]),
        builder: (context, _) {
          final busy = _measuring.running;
          final results = _run.results;
          return UsirPage(
            title: texts.measureConnection,
            children: [
              NoticeCard(text: texts.measureConnectionHow),
              LabeledField(
                label: texts.measureServer,
                field: (label) => TextField(
                  key: const Key('measure.server'),
                  controller: _server,
                  enabled: !busy,
                  autocorrect: false,
                  keyboardType: TextInputType.url,
                  textInputAction: TextInputAction.next,
                  decoration: InputDecoration(
                    label: label,
                    helperText: texts.measureServerHelper,
                  ),
                ),
              ),
              LabeledField(
                label: texts.measureNetwork,
                field: (label) => TextField(
                  key: const Key('measure.network'),
                  controller: _network,
                  enabled: !busy,
                  autocorrect: false,
                  decoration: InputDecoration(
                    label: label,
                    helperText: texts.measureNetworkHelper,
                  ),
                ),
              ),
              if (_measuring.error != null)
                ActionError(action: _measuring, describe: _errorText),
              if (_run.running) ...[
                ProgressLine(
                  label: texts.measureRunning,
                  value:
                      (_run.progress?.done.toDouble() ?? 0) /
                      ConnectionPage.rounds,
                  detail: texts.measureRounds(
                    _run.progress?.done.toInt() ?? 0,
                    ConnectionPage.rounds,
                  ),
                ),
                StopButton(run: _run),
              ] else
                UsirButton(
                  key: const Key('measure.start'),
                  label: texts.measureStart,
                  busy: busy,
                  onPressed: _ready ? _start : null,
                ),
              if (!busy && results.isNotEmpty) SavedNotice(onShare: _share),
              if (results.isNotEmpty) StepRows(results: results),
            ],
          );
        },
      ),
    );
  }

  static String _errorText(BuildContext context, UsirError error) =>
      error.kind == ErrorKind.invalidInput
      ? MeasureLocalizations.of(context).measureServerInvalid
      : measureErrorText(context, error);
}
