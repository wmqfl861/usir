// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/diagnostics.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/push.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../platform/push.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/user_action.dart';
import '../account/login_texts.dart';
import '../common/common.dart';
import 'connection_page.dart';
import 'l10n/measure_localizations.dart';
import 'measure_kit.dart';
import 'measurement_log.dart';
import 'measuring.dart';
import 'step_rows.dart';

/// Measures whether the phone hears of messages while nobody looks at it, and
/// how late (`core/usir-measure/src/notices.rs`). The tester closes the app
/// meanwhile, and comes back the next day.
class NoticesPage extends StatefulWidget {
  const NoticesPage({super.key, required this.kit, required this.push});

  /// What the pages work with.
  final MeasureKit kit;

  /// By which way the phone hears of messages.
  final PhonePush push;

  /// How many messages come, and in what time.
  static const day = (messages: 48, time: Duration(days: 1));
  static const hour = (messages: 12, time: Duration(hours: 1));

  @override
  State<NoticesPage> createState() => _NoticesPageState();
}

class _NoticesPageState extends State<NoticesPage> {
  late final _server = TextEditingController(
    text: widget.kit.settings.serverName ?? Uri.tryParse(measureServer)?.host,
  );
  final _inviteCode = TextEditingController();
  late final _phoneSettings = TextEditingController(
    text: widget.kit.settings.phoneSettings,
  );
  final _reading = UserAction();
  final _working = UserAction();

  NoticeTest? _test;
  ({int messages, Duration time}) _length = NoticesPage.day;

  /// How the messages came, up to the last look at the server.
  List<Measurement> _results = const [];

  /// The file that they are in, once the test has ended.
  ResultFile? _file;

  late DiagnosticsApi _diagnostics;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _diagnostics = CoreScope.of(context).diagnostics();
    if (_test == null) _open();
  }

  @override
  void dispose() {
    _server.dispose();
    _inviteCode.dispose();
    _phoneSettings.dispose();
    _reading.dispose();
    _working.dispose();
    super.dispose();
  }

  Future<void> _open() async {
    await _read();
    if (_test is NoticeTest_Started) await _look();
  }

  Future<void> _read() => _reading.run(() async {
    _test = await _diagnostics.noticeTest();
  });

  String? get _code => switch (_inviteCode.text.trim()) {
    '' => null,
    final code => code,
  };

  Future<void> _prepare() async {
    FocusScope.of(context).unfocus();
    final kit = widget.kit;
    final server = _server.text.trim();
    _file = null;
    await _working.run(() async {
      kit.settings = kit.settings.copyWith(serverName: server);
      await _diagnostics.prepareTestAccount(server: server, inviteCode: _code);
    });
    await _read();
  }

  Future<void> _start(NoticeTestWay way) async {
    FocusScope.of(context).unfocus();
    final kit = widget.kit;
    final settings = _phoneSettings.text.trim();
    final length = _length;
    _results = const [];
    await _working.run(() async {
      kit.settings = kit.settings.copyWith(phoneSettings: settings);
      await _diagnostics.startNoticeTest(
        way: way,
        messages: length.messages,
        minutes: length.time.inMinutes,
        inviteCode: _code,
      );
    });
    await _read();
  }

  Future<void> _look() => _working.run(() async {
    _results = await _diagnostics.measureNotices();
  });

  Future<void> _end({required bool isOver}) async {
    final texts = MeasureLocalizations.of(context);
    final end =
        isOver ||
        await confirm(
          context,
          title: texts.measureNoticesEndAsk,
          text: texts.measureNoticesEndText,
          confirmLabel: texts.measureNoticesEnd,
        );
    if (!end) return;
    final kit = widget.kit;
    await _working.run(() async {
      // Unless they are in the file, and only the account is still here.
      if (_file == null) {
        final results = await _diagnostics.measureNotices();
        final phone = await kit.phone.model();
        final label = '${phone.model}-${kit.settings.phoneSettings}';
        kit.log.add(label, results, phone: phone);
        _results = results;
        _file = kit.log.file(label);
      }
      await _diagnostics.endTestAccount();
    });
    await _read();
  }

  Future<void> _discard() async {
    final texts = MeasureLocalizations.of(context);
    final discard =
        _test is! NoticeTest_Started ||
        await confirm(
          context,
          title: texts.measureNoticesDiscardAsk,
          text: texts.measureNoticesDiscardText,
          confirmLabel: texts.measureDelete,
          danger: true,
        );
    if (!discard) return;
    await _working.run(_diagnostics.endTestAccount);
    _results = const [];
    await _read();
  }

  @override
  Widget build(BuildContext context) {
    final title = MeasureLocalizations.of(context).measureNotices;
    return CoreValue<PushState>(
      stream: (core) => core.push().state(),
      builder: (context, push) => ListenableBuilder(
        listenable: Listenable.merge([
          _reading,
          _working,
          _server,
          _phoneSettings,
          widget.push.ways,
          widget.push.problem,
        ]),
        builder: (context, _) => switch ((_test, _reading.error)) {
          (null, null) => UsirPage.custom(
            title: title,
            body: const PageLoading(),
          ),
          (null, final error?) => UsirPage.custom(
            title: title,
            body: PageError(error: error, onRetry: _open),
          ),
          (final test?, _) => UsirPage(
            title: title,
            children: switch (test) {
              NoticeTest_None() => _toPrepare(),
              NoticeTest_Prepared() => _toStart(push),
              NoticeTest_Started(:final untilMs) => _goingOn(untilMs),
            },
          ),
        },
      ),
    );
  }

  List<Widget> _toPrepare() {
    final texts = MeasureLocalizations.of(context);
    return [
      if (_file case final file?) ...[
        SavedNotice(onShare: () => widget.kit.share(file)),
        StepRows(results: _results),
      ] else
        NoticeCard(text: texts.measureNoticesHow),
      _field(
        key: const Key('measure.serverName'),
        controller: _server,
        label: texts.measureServerName,
        helper: texts.measureServerNameHelper,
        keyboard: TextInputType.url,
      ),
      _inviteCodeField(),
      ..._error(),
      UsirButton(
        key: const Key('measure.prepare'),
        label: texts.measurePrepare,
        busy: _working.running,
        onPressed: _server.text.trim().isEmpty ? null : _prepare,
      ),
    ];
  }

  List<Widget> _toStart(PushState? registered) {
    final texts = MeasureLocalizations.of(context);
    final push = widget.push;
    final way = _wayNow(registered);
    return [
      Section(
        title: texts.measureNoticesWay,
        children: [
          for (final row in push.ways.value.possible)
            ChoiceRow(
              key: Key('measure.way.${row.name}'),
              title: wayName(texts, _tested(row)),
              subtitle: switch (row) {
                NoticeWay.google => texts.measureWayGoogleAbout,
                NoticeWay.unifiedPush => texts.measureWayUnifiedPushAbout,
                NoticeWay.ownConnection => texts.measureWayOwnConnectionAbout,
              },
              selected: switch (push.ways.value.chosen) {
                null => _tested(row) == way,
                final chosen => chosen == row,
              },
              onTap: _working.running ? null : () => push.choose(row),
            ),
        ],
      ),
      if (push.problem.value case final problem?)
        _problemNotice(problem)
      else if (way == null)
        ProgressLine(label: texts.measureNoticesRegistering),
      Section(
        title: texts.measureNoticesTime,
        children: [
          for (final (name, title, length) in [
            ('day', texts.measureNoticesDay, NoticesPage.day),
            ('hour', texts.measureNoticesHour, NoticesPage.hour),
          ])
            ChoiceRow(
              key: Key('measure.$name'),
              title: title,
              subtitle: texts.measureNoticesMessages(length.messages),
              selected: _length == length,
              onTap: () => setState(() => _length = length),
            ),
        ],
      ),
      _field(
        key: const Key('measure.phoneSettings'),
        controller: _phoneSettings,
        label: texts.measurePhoneSettings,
        helper: texts.measurePhoneSettingsHelper,
      ),
      _inviteCodeField(),
      ..._error(),
      UsirButton(
        key: const Key('measure.start'),
        label: texts.measureStart,
        busy: _working.running,
        onPressed: way == null || _phoneSettings.text.trim().isEmpty
            ? null
            : () => _start(way),
      ),
      _discardButton(),
    ];
  }

  List<Widget> _goingOn(int untilMs) {
    final texts = MeasureLocalizations.of(context);
    final until = DateTime.fromMillisecondsSinceEpoch(untilMs);
    final isOver = !clock.now().isBefore(until);
    return [
      NoticeCard(
        text: isOver
            ? texts.measureNoticesOver
            : texts.measureNoticesOn(fullTime(context, until)),
      ),
      if (_results.isEmpty)
        Section(
          title: texts.measureResults,
          children: [SectionRow(title: texts.measureNoResults)],
        )
      else
        StepRows(results: _results),
      ..._error(),
      if (!isOver)
        UsirButton(
          key: const Key('measure.look'),
          label: texts.measureNoticesLook,
          busy: _working.running,
          onPressed: _look,
        ),
      UsirButton(
        key: const Key('measure.end'),
        label: texts.measureNoticesEnd,
        rank: isOver ? ButtonRank.primary : ButtonRank.secondary,
        busy: isOver && _working.running,
        onPressed: !isOver && _working.running
            ? null
            : () => _end(isOver: isOver),
      ),
      _discardButton(),
    ];
  }

  /// By which way the phone hears of messages now; null while there is none,
  /// and until the server knows.
  NoticeTestWay? _wayNow(PushState? registered) {
    if (widget.push.ways.value.chosen == NoticeWay.ownConnection) {
      return widget.push.problem.value == NoticeProblem.notAllowed
          ? null
          : NoticeTestWay.ownConnection;
    }
    return switch (registered) {
      PushState(registered: true, :final way?) => switch (way) {
        PushWay_Apple() => NoticeTestWay.apple,
        PushWay_Google() => NoticeTestWay.google,
        PushWay_UnifiedPush() => NoticeTestWay.unifiedPush,
      },
      _ => null,
    };
  }

  static NoticeTestWay _tested(NoticeWay way) => switch (way) {
    NoticeWay.google => NoticeTestWay.google,
    NoticeWay.unifiedPush => NoticeTestWay.unifiedPush,
    NoticeWay.ownConnection => NoticeTestWay.ownConnection,
  };

  Widget _problemNotice(NoticeProblem problem) {
    final texts = MeasureLocalizations.of(context);
    return NoticeCard(
      tone: Tone.warning,
      text: switch (problem) {
        NoticeProblem.notAllowed => texts.measureNoticesNotAllowed,
        NoticeProblem.noService => texts.measureNoticesNoService,
        NoticeProblem.serviceNotSupported => texts.measureNoticesNotSupported,
        NoticeProblem.heldBack => texts.measureNoticesHeldBack,
      },
      actions: [
        if (problem == NoticeProblem.heldBack)
          UsirButton(
            key: const Key('measure.allow'),
            label: texts.measureNoticesAllow,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: widget.push.askToWorkAsleep,
          ),
      ],
    );
  }

  Widget _field({
    required Key key,
    required TextEditingController controller,
    required String label,
    required String helper,
    TextInputType? keyboard,
  }) => LabeledField(
    label: label,
    field: (label) => TextField(
      key: key,
      controller: controller,
      enabled: !_working.running,
      autocorrect: false,
      keyboardType: keyboard,
      decoration: InputDecoration(label: label, helperText: helper),
    ),
  );

  Widget _inviteCodeField() {
    final texts = MeasureLocalizations.of(context);
    return _field(
      key: const Key('measure.inviteCode'),
      controller: _inviteCode,
      label: texts.measureInviteCode,
      helper: texts.measureInviteCodeHelper,
    );
  }

  Widget _discardButton() => UsirButton(
    key: const Key('measure.discard'),
    label: MeasureLocalizations.of(context).measureNoticesDiscard,
    rank: ButtonRank.plain,
    danger: true,
    onPressed: _working.running ? null : _discard,
  );

  List<Widget> _error() => [
    if (_working.error != null)
      ActionError(action: _working, describe: _errorText),
  ];

  String _errorText(BuildContext context, UsirError error) {
    final texts = MeasureLocalizations.of(context);
    return switch (error.code) {
      'USIR_DIAGNOSTICS_BUSY' => texts.measureBusy,
      'USIR_DIAGNOSTICS_ACCOUNT_IN_USE' => texts.measureAccountInUse,
      'USIR_DIAGNOSTICS_NOTHING_LATER' => texts.measureNothingLater,
      UsirErrorCodes.authInviteCodeRequired ||
      UsirErrorCodes.authInviteCodeInvalid => logInErrorText(
        context,
        error,
        LoginMethod.key,
      ),
      _ => serverErrorText(context, error, _server.text.trim()),
    };
  }
}
