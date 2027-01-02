// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/backup.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/task.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/phone_settings.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../backup/backup_texts.dart';
import '../backup/files_left_page.dart';
import '../backup/l10n/backup_localizations.dart';
import '../backup/transfer_page.dart';
import '../common/common.dart';
import '../security/l10n/security_localizations.dart';
import 'l10n/moving_localizations.dart';
import 'migration_errors.dart';

/// The new phone and the old one side by side, in the same network:
/// everything goes from one to the other. The new phone shows a QR code,
/// which the old one has scanned before it comes here (`SendPage`). With a
/// regular account the user then types on the new phone the digits that the
/// old one shows: so the new phone knows that nobody else has connected in
/// its place.
///
/// Closes with true once everything has moved, and on the new phone when at
/// least every message has. On the old phone it closes with false when the
/// user wants to scan again. Whoever leaves it earlier ends it on both.
class MigrationPage extends StatefulWidget {
  const MigrationPage({
    super.key,
    required this.isNewPhone,
    required this.start,
    this.onMoved,
  });

  /// Whether this is the new phone, to which everything goes.
  final bool isNewPhone;

  /// Starts it: waits for the old phone, or connects to the new one.
  final Future<Migration> Function() start;

  /// Hears that everything has moved while the user still reads about it.
  final VoidCallback? onMoved;

  @override
  State<MigrationPage> createState() => _MigrationPageState();
}

class _MigrationPageState extends State<MigrationPage> {
  final _start = UserAction();
  final _enter = UserAction();
  final _stop = UserAction();
  final _digits = TextEditingController();
  Migration? _migration;
  StreamSubscription<MigrationState>? _states;
  MigrationState? _state;

  /// Whether an attempt has failed since the page came up, after which the
  /// new phone shows another QR code.
  bool _hasFailed = false;

  /// Whether the digits typed last were wrong.
  bool _isWrong = false;

  /// Whether the user has said that the old phone shows no digits.
  bool _isStranger = false;

  /// How far it was when that was last heard of; null as long as the new phone
  /// has got nothing.
  TaskProgress? _last;

  @override
  void initState() {
    super.initState();
    _begin();
  }

  @override
  void dispose() {
    _start.dispose();
    _enter.dispose();
    _stop.dispose();
    _digits.dispose();
    _end();
    super.dispose();
  }

  Future<void> _begin() async {
    Migration? started;
    await _start.run(() async => started = await widget.start());
    final migration = started;
    if (migration == null) return;
    _migration = migration;
    if (!mounted) return _end();
    _states = migration.states().listen(_take);
  }

  void _take(MigrationState state) {
    setState(() => _note(state));
    if (state is MigrationState_Done) widget.onMoved?.call();
  }

  void _note(MigrationState state) {
    switch (state) {
      case MigrationState_ShowQrCode():
        _hasFailed |=
            _state is MigrationState_Connecting ||
            _state is MigrationState_EnterNumbers;
      case MigrationState_EnterNumbers()
          when _state is! MigrationState_EnterNumbers:
        _digits.clear();
        _enter.clear();
        _isWrong = false;
      case MigrationState_Transferring(:final progress):
        _last = progress;
      case MigrationState_EnterNumbers() ||
          MigrationState_Connecting() ||
          MigrationState_ShowNumbers() ||
          MigrationState_Done() ||
          MigrationState_Failed():
        break;
    }
    _state = state;
  }

  /// Ends it on both phones, unless it is over. A QR code is of no use from
  /// then on.
  Future<void> _end() async {
    unawaited(_states?.cancel());
    final migration = _migration;
    _migration = null;
    if (migration == null) return;
    try {
      await migration.cancel();
    } on UsirError {
      // The other phone notices that nobody is there.
    } finally {
      migration.dispose();
    }
  }

  Future<void> _again() async {
    unawaited(_end());
    setState(() {
      _state = null;
      _last = null;
      _hasFailed = _isStranger = false;
    });
    await _begin();
  }

  Future<void> _onDigits(String digits) async {
    bool? isRight;
    await _enter.run(
      () async => isRight = await _migration?.enterNumbers(digits: digits),
    );
    if (isRight != false || !mounted) return;
    _digits.clear();
    setState(() => _isWrong = true);
  }

  /// What comes of it is the last state.
  Future<void> _onStop() => _stop.run(() async => _migration?.cancel());

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_start, _enter, _stop]),
    builder: (context, _) => switch (_state) {
      null => switch (_start.error) {
        final error? => _failed(context, error),
        null => KeepScreenOn(
          child: UsirPage.custom(
            title: widget.isNewPhone
                ? MovingLocalizations.of(context).movingPhone
                : MovingLocalizations.of(context).movingSend,
            body: const PageLoading(),
          ),
        ),
      },
      MigrationState_Done(:final report) => _done(context, report),
      MigrationState_Failed(:final error) => _failed(context, error),
      final state => KeepScreenOn(child: _underWay(context, state)),
    },
  );

  Widget _underWay(BuildContext context, MigrationState state) {
    final texts = MovingLocalizations.of(context);
    return switch (state) {
      MigrationState_ShowQrCode(:final code) => _showCode(context, code),
      MigrationState_ShowNumbers(:final digits) => StepPage(
        heading: texts.movingDigits,
        intro: texts.movingDigitsText,
        children: [
          DigitsToType(digits: digits),
          ProgressLine(label: texts.movingWaitingNew),
        ],
      ),
      MigrationState_EnterNumbers() => _askDigits(context),
      MigrationState_Transferring(:final progress) => TransferPage(
        heading: widget.isNewPhone ? texts.movingComing : texts.movingGoing,
        intro: texts.movingStayBoth,
        progress: progress,
        onStop: _stop.running ? null : _onStop,
      ),
      MigrationState_Connecting() ||
      MigrationState_Done() ||
      MigrationState_Failed() => StepPage(
        heading: texts.movingConnecting,
        children: [
          ProgressLine(
            label: widget.isNewPhone
                ? texts.movingConnectingOld
                : texts.movingConnectingNew,
          ),
        ],
      ),
    };
  }

  Widget _showCode(BuildContext context, MigrationQrCode code) {
    final texts = MovingLocalizations.of(context);
    return SecretScreen(
      child: StepPage(
        heading: texts.movingShow,
        intro: texts.movingShowText(
          SecurityLocalizations.of(context).securityNewPhoneStrip,
          texts.movingSend,
        ),
        children: [
          if (_hasFailed)
            NoticeCard(
              tone: Tone.warning,
              text: texts.movingShowAgain,
              announce: true,
            ),
          Center(
            child: QrCodeImage(
              key: const Key('migration.code'),
              data: code.content,
              semanticLabel: texts.movingShowCode,
            ),
          ),
          Section(
            footer: texts.movingThisPhoneText,
            children: [
              SectionRow(
                title: texts.movingThisPhone,
                subtitle: code.deviceId,
                isCode: true,
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _askDigits(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    final isBusy = _enter.running || _stop.running;
    return StepPage(
      heading: texts.movingEnter,
      intro: texts.movingEnterText,
      children: [
        CodeField(
          key: const Key('migration.field'),
          controller: _digits,
          label: texts.movingEnterField,
          isFromMessage: false,
          enabled: !isBusy,
          error: _isWrong ? texts.movingEnterWrong : null,
          onCompleted: _onDigits,
        ),
        if (_enter.error case final error?) ErrorNotice(error: error),
        NoticeCard(
          tone: Tone.warning,
          title: texts.movingNoDigits,
          text: texts.movingNoDigitsText,
          actions: [
            UsirButton(
              key: const Key('migration.noDigits'),
              label: texts.movingNoDigitsGo,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: isBusy
                  ? null
                  : () {
                      _isStranger = true;
                      _onStop();
                    },
            ),
          ],
        ),
      ],
    );
  }

  Widget _done(BuildContext context, TransferReport report) {
    final texts = MovingLocalizations.of(context);
    final backupTexts = BackupLocalizations.of(context);
    final isNewPhone = widget.isNewPhone;
    return PageResult(
      result: true,
      child: StepPage(
        heading: isNewPhone ? texts.movingAllHere : texts.movingAllSent,
        intro: isNewPhone
            ? texts.movingAllHereText(
                report.messages,
                report.conversations,
                report.files,
              )
            : texts.movingAllSentText(texts.movingStart),
        actions: [
          UsirButton(
            key: const Key('migration.done'),
            label: CommonLocalizations.of(context).commonDone,
            onPressed: () => closePage(context, true),
          ),
        ],
        children: [
          if (report.leftOut > 0)
            NoticeCard(
              tone: Tone.warning,
              text: texts.movingLeftOut(report.leftOut),
            ),
          if (isNewPhone && report.needsUpdate)
            NoticeCard(
              tone: Tone.warning,
              title: texts.movingUpdate,
              text: texts.movingUpdateText,
            ),
          if (isNewPhone && report.unsent > 0)
            NoticeCard(
              title: backupTexts.backupImportedUnsent(report.unsent),
              text: backupTexts.backupImportedUnsentText,
            ),
        ],
      ),
    );
  }

  Widget _failed(BuildContext context, UsirError error) {
    final texts = MovingLocalizations.of(context);
    final isNewPhone = widget.isNewPhone;
    if (isNewPhone &&
        (error.code == BackupErrorCodes.filesDoNotFit ||
            (_last?.hasMessages ?? false))) {
      return FilesLeftPage(
        isFromFile: false,
        error: error,
        missing: _last?.missing,
        onAgain: _again,
      );
    }
    final isRefused = _isStranger || error.code == MigrationErrorCodes.refused;
    final (heading, intro) = switch (error) {
      _ when isRefused => (
        isNewPhone ? texts.movingRefusedNew : texts.movingRefusedOld,
        null,
      ),
      UsirError(code: MigrationErrorCodes.notNearby) => (
        texts.movingFar,
        texts.movingFarText,
      ),
      UsirError(code: MigrationErrorCodes.interrupted) => (
        texts.movingBroken,
        texts.movingBrokenText,
      ),
      UsirError(code: MigrationErrorCodes.otherPhone) => (
        texts.movingOtherPhone,
        texts.movingOtherPhoneText,
      ),
      UsirError(code: CoreErrorCodes.archiveStorageFull) when isNewPhone => (
        texts.movingFull,
        texts.movingFullText,
      ),
      UsirError(kind: ErrorKind.cancelled) => (
        texts.movingStopped,
        _last == null ? texts.movingStoppedText : texts.movingStoppedPart,
      ),
      _ => (texts.movingFailed, null),
    };
    return StepPage(
      heading: heading,
      intro: intro,
      actions: [
        UsirButton(
          key: const Key('migration.again'),
          label: isNewPhone ? texts.movingAgain : texts.movingScanAgain,
          onPressed: isNewPhone ? _again : () => closePage(context, false),
        ),
        UsirButton(
          key: const Key('migration.over'),
          label: MaterialLocalizations.of(context).okButtonLabel,
          rank: ButtonRank.plain,
          onPressed: () => closePage(context),
        ),
      ],
      children: [
        if (isRefused) ...[
          NoticeCard(
            tone: Tone.danger,
            text: isNewPhone
                ? texts.movingRefusedNewText
                : texts.movingRefusedOldText,
            announce: true,
          ),
          NoticeCard(text: texts.movingRefusedGo),
        ] else if (intro == null)
          ErrorNotice(error: error),
        // Nothing says whether that is it (`docs/protocol/wp5-session.md`,
        // "两个平台的本地网络权限").
        if (error.code == MigrationErrorCodes.notNearby &&
            defaultTargetPlatform == TargetPlatform.iOS)
          NoticeCard(
            title: texts.movingLocalNetwork,
            text: texts.movingLocalNetworkText,
            actions: const [
              PhoneSettingsButton(
                key: Key('migration.settings'),
                rank: ButtonRank.plain,
              ),
            ],
          ),
      ],
    );
  }
}

/// The digits that the user types on the other phone, in two groups.
class DigitsToType extends StatelessWidget {
  const DigitsToType({super.key, required this.digits});

  final String digits;

  @override
  Widget build(BuildContext context) {
    final half = digits.length ~/ 2;
    return Semantics(
      // One by one, not as a number.
      label: digits.split('').join(' '),
      excludeSemantics: true,
      child: Text(
        '${digits.substring(0, half)} ${digits.substring(half)}',
        textAlign: TextAlign.center,
        style: Theme.of(context).textTheme.displayMedium!
            .copyWith(fontFeatures: const [FontFeature.tabularFigures()]),
      ),
    );
  }
}
