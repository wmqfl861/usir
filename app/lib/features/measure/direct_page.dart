// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/diagnostics.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/measure_localizations.dart';
import 'measure_kit.dart';
import 'measurement_run.dart';
import 'measuring.dart';
import 'step_rows.dart';
import 'test_account.dart';

/// Measures how often two phones connect directly, and how long it takes
/// (`core/usir-measure/src/direct.rs`). One of them waits; the tester with the
/// other one types in the account that the first one shows.
class DirectPage extends StatefulWidget {
  const DirectPage({super.key, required this.kit});

  /// What the pages work with.
  final MeasureKit kit;

  /// How often one phone connects to the other.
  static const rounds = 20;

  /// How much of a network's name the other phone takes.
  static const longestNetwork = 40;

  @override
  State<DirectPage> createState() => _DirectPageState();
}

/// What a phone does in the test.
enum _Role { wait, connect }

class _DirectPageState extends State<DirectPage> {
  late final _network = TextEditingController(
    text: widget.kit.settings.network,
  );
  final _other = TextEditingController();
  final _inviteCode = TextEditingController();
  final _reading = UserAction();
  final _working = UserAction();
  late final _run = MeasurementRun(
    log: widget.kit.log,
    phone: widget.kit.phone,
  );

  /// The account for the tests, and whether a test of the notices needs it
  /// too; null until the page knows.
  ({String? id, bool isNeeded})? _account;
  late bool? _inMainland = widget.kit.settings.inMainland;
  _Role? _role;

  /// What the results belong to, once there are some.
  String? _measured;

  late DiagnosticsApi _diagnostics;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _diagnostics = CoreScope.of(context).diagnostics();
    if (_account == null) _read();
  }

  @override
  void dispose() {
    _network.dispose();
    _other.dispose();
    _inviteCode.dispose();
    _reading.dispose();
    _working.dispose();
    _run.dispose();
    super.dispose();
  }

  Future<void> _read() => _reading.run(() async {
    _account = (
      id: await _diagnostics.testAccount(),
      isNeeded: await _diagnostics.noticeTest() is NoticeTest_Started,
    );
  });

  /// This phone's network, null until the tester has said all of it.
  TestNetwork? get _here => switch ((_network.trimmed, _inMainland)) {
    (final name?, final inMainland?) => TestNetwork(
      name: name,
      inMainland: inMainland,
    ),
    _ => null,
  };

  void _remember(TestNetwork here) {
    final kit = widget.kit;
    kit.settings = kit.settings.copyWith(
      network: here.name,
      inMainland: here.inMainland,
    );
  }

  Future<void> _wait(TestNetwork here) async {
    FocusScope.of(context).unfocus();
    await _working.run(() async {
      _remember(here);
      await _run.run(
        here.name,
        () => _diagnostics.waitForPhones(network: here),
      );
    });
  }

  Future<void> _connect(TestNetwork here, String other) async {
    FocusScope.of(context).unfocus();
    await _working.run(() async {
      _remember(here);
      final there = await _diagnostics.meetPhone(userId: other);
      final label = '${here.name} + ${there.name}';
      _measured = label;
      await _run.run(
        label,
        () => _diagnostics.measureDirect(
          userId: other,
          rounds: DirectPage.rounds,
        ),
        inMainland: here.inMainland && there.inMainland,
      );
    });
  }

  Future<void> _share() async {
    final file = widget.kit.log.file(_measured!);
    if (file != null) await widget.kit.share(file);
  }

  Future<void> _endAccount() async {
    await _working.run(_diagnostics.endTestAccount);
    await _read();
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    final title = texts.measureDirect;
    return LeavingStops(
      run: _run,
      means: _role == _Role.wait
          ? texts.measureLeaveWaiting
          : texts.measureLeaveConnection,
      child: ListenableBuilder(
        listenable: Listenable.merge([
          _reading,
          _working,
          _run,
          _network,
          _other,
        ]),
        builder: (context, _) => switch ((_account, _reading.error)) {
          (null, null) => UsirPage.custom(
            title: title,
            body: const PageLoading(),
          ),
          (null, final error?) => UsirPage.custom(
            title: title,
            body: PageError(error: error, onRetry: _read),
          ),
          ((:final id, :final isNeeded), _) => UsirPage(
            title: title,
            children: [
              NoticeCard(text: texts.measureDirectHow),
              if (id == null)
                ..._toPrepare()
              else ...[
                ..._about(),
                if (_role == _Role.wait) ..._toWait(id),
                if (_role == _Role.connect) ..._toConnect(),
                if (!isNeeded && !_run.running) _endButton(),
              ],
            ],
          ),
        },
      ),
    );
  }

  List<Widget> _toPrepare() => [
    Text(MeasureLocalizations.of(context).measureDirectPrepare),
    TestAccountForm(kit: widget.kit, inviteCode: _inviteCode, onMade: _read),
  ];

  /// What both testers say about their phones.
  List<Widget> _about() {
    final texts = MeasureLocalizations.of(context);
    final busy = _working.running;
    return [
      MeasureField(
        key: const Key('measure.network'),
        controller: _network,
        label: texts.measureNetwork,
        helper: texts.measureNetworkHelper,
        enabled: !busy,
        longest: DirectPage.longestNetwork,
      ),
      Section(
        title: texts.measurePlace,
        children: [
          for (final (name, title, inMainland) in [
            ('mainland', texts.measureInMainland, true),
            ('elsewhere', texts.measureElsewhere, false),
          ])
            ChoiceRow(
              key: Key('measure.$name'),
              title: title,
              selected: _inMainland == inMainland,
              onTap: busy
                  ? null
                  : () => setState(() => _inMainland = inMainland),
            ),
        ],
      ),
      Section(
        title: texts.measureRole,
        children: [
          for (final role in _Role.values)
            ChoiceRow(
              key: Key('measure.role.${role.name}'),
              title: switch (role) {
                _Role.wait => texts.measureRoleWait,
                _Role.connect => texts.measureRoleConnect,
              },
              selected: _role == role,
              onTap: busy ? null : () => setState(() => _role = role),
            ),
        ],
      ),
    ];
  }

  List<Widget> _toWait(String account) {
    final texts = MeasureLocalizations.of(context);
    final here = _here;
    return [
      Section(
        footer: texts.measureTestAccountAbout,
        children: [CopyRow(title: texts.measureTestAccount, value: account)],
      ),
      ..._error(),
      if (_run.running) ...[
        ProgressLine(
          label: texts.measureWaiting,
          detail: texts.measureWaitingCount(_run.progress?.done.toInt() ?? 0),
        ),
        StopButton(run: _run),
      ] else
        UsirButton(
          key: const Key('measure.wait'),
          label: texts.measureWait,
          busy: _working.running,
          onPressed: here == null ? null : () => _wait(here),
        ),
    ];
  }

  List<Widget> _toConnect() {
    final texts = MeasureLocalizations.of(context);
    final (here, other) = (_here, _other.trimmed);
    final busy = _working.running;
    final results = _run.results;
    return [
      MeasureField(
        key: const Key('measure.other'),
        controller: _other,
        label: texts.measureOtherAccount,
        helper: texts.measureOtherAccountHelper,
        enabled: !busy,
      ),
      ..._error(),
      if (_run.running) ...[
        ProgressLine(
          label: texts.measureRunning,
          value: (_run.progress?.done.toDouble() ?? 0) / DirectPage.rounds,
          detail: texts.measureRounds(
            _run.progress?.done.toInt() ?? 0,
            DirectPage.rounds,
          ),
        ),
        StopButton(run: _run),
      ] else
        UsirButton(
          key: const Key('measure.start'),
          label: texts.measureStart,
          busy: busy,
          onPressed: here == null || other == null
              ? null
              : () => _connect(here, other),
        ),
      if (!busy && results.isNotEmpty) SavedNotice(onShare: _share),
      if (results.isNotEmpty) StepRows(results: results),
    ];
  }

  Widget _endButton() => UsirButton(
    key: const Key('measure.discard'),
    label: MeasureLocalizations.of(context).measureEndAccount,
    rank: ButtonRank.plain,
    onPressed: _working.running ? null : _endAccount,
  );

  List<Widget> _error() => [
    if (_working.error != null)
      ActionError(action: _working, describe: _errorText),
  ];

  static String _errorText(BuildContext context, UsirError error) {
    final texts = MeasureLocalizations.of(context);
    return switch (error) {
      UsirError(code: 'USIR_DIAGNOSTICS_NOBODY_THERE') =>
        texts.measureNobodyThere,
      UsirError(kind: ErrorKind.invalidInput) => texts.measureOtherAccountWrong,
      _ => measureErrorText(context, error),
    };
  }
}
