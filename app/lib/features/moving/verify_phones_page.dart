// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'emoji_to_compare.dart';
import 'l10n/moving_localizations.dart';

/// The new phone and the old one side by side: both show seven emoji, which
/// are the same as long as nobody is in between, and once the user has said
/// so on both of them, the new phone has the encryption keys of the account.
///
/// On the new phone this closes with true then. On the old one it says so,
/// and closes with false when the user wants to see who it is that logs in.
/// Whoever leaves it earlier ends it on both.
class VerifyPhonesPage extends StatefulWidget {
  const VerifyPhonesPage({
    super.key,
    required this.isNewPhone,
    required this.start,
  });

  /// Whether this is the new phone, which has asked the old one.
  final bool isNewPhone;

  /// Starts it: asks the old phone, or accepts what the new one has asked
  /// for.
  final Future<DeviceVerification> Function() start;

  @override
  State<VerifyPhonesPage> createState() => _VerifyPhonesPageState();
}

class _VerifyPhonesPageState extends State<VerifyPhonesPage> {
  final _start = UserAction();
  final _answer = UserAction();
  DeviceVerification? _verification;
  StreamSubscription<VerificationState>? _states;
  VerificationState? _state;

  /// The emoji, which stay until the other phone has answered, too.
  List<VerificationEmoji> _emoji = const [];

  /// Whether the two phones are still at it.
  bool get _isUnderWay => switch (_state) {
    null => _start.error == null,
    VerificationState_Waiting() ||
    VerificationState_Compare() ||
    VerificationState_WaitingForOther() => true,
    VerificationState_Done() || VerificationState_Ended() => false,
  };

  @override
  void initState() {
    super.initState();
    _begin();
  }

  @override
  void dispose() {
    _start.dispose();
    _answer.dispose();
    _end();
    super.dispose();
  }

  Future<void> _begin() async {
    DeviceVerification? started;
    await _start.run(() async => started = await widget.start());
    final verification = started;
    if (verification == null) return;
    _verification = verification;
    if (!mounted) return _end();
    _states = verification.states().listen(_take);
  }

  void _take(VerificationState state) {
    setState(() {
      _state = state;
      if (state case VerificationState_Compare(:final emoji)) _emoji = emoji;
    });
    if (state is VerificationState_Done && widget.isNewPhone) {
      closePageOf(context, true);
    }
  }

  /// Ends it on both phones, unless it is over.
  Future<void> _end() async {
    unawaited(_states?.cancel());
    final verification = _verification;
    _verification = null;
    if (verification == null) return;
    try {
      await verification.cancel();
    } on UsirError {
      // The other phone gives up on its own after a while.
    } finally {
      verification.dispose();
    }
  }

  Future<void> _again() async {
    unawaited(_end());
    _answer.clear();
    setState(() {
      _state = null;
      _emoji = const [];
    });
    await _begin();
  }

  Future<void> _onAnswer({required bool same}) =>
      _answer.run(() async => _verification?.confirm(same: same));

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_start, _answer]),
    builder: (context, _) {
      final page = _page(context);
      // The user looks at one phone while the other one waits, and a phone
      // that has gone to sleep does not answer in time.
      return _isUnderWay ? KeepScreenOn(child: page) : page;
    },
  );

  Widget _page(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    return switch (_state) {
      null => switch (_start.error) {
        UsirError(kind: ErrorKind.notFound) => _Over(
          heading: widget.isNewPhone
              ? texts.movingNoPhone
              : texts.movingAskedGone,
          intro: widget.isNewPhone
              ? texts.movingNoPhoneText
              : texts.movingAskedGoneText,
        ),
        final error => UsirPage.custom(
          title: texts.movingVerify,
          body: error == null
              ? const PageLoading()
              : PageError(error: error, onRetry: _begin),
        ),
      },
      VerificationState_Waiting() => StepPage(
        heading: texts.movingWait,
        intro: texts.movingWaitText(texts.movingAskedStrip, texts.movingMe),
        children: [ProgressLine(label: texts.movingWaiting)],
      ),
      VerificationState_Compare() => _compare(context),
      VerificationState_WaitingForOther() => StepPage(
        heading: texts.movingOther,
        intro: texts.movingOtherText(texts.movingSame),
        children: [
          EmojiToCompare(emoji: _emoji),
          ProgressLine(
            label: widget.isNewPhone
                ? texts.movingWaiting
                : texts.movingWaitingNew,
          ),
        ],
      ),
      // The new phone goes on by itself.
      VerificationState_Done() when widget.isNewPhone => UsirPage.custom(
        title: texts.movingVerify,
        body: const PageLoading(),
      ),
      VerificationState_Done() => _Over(
        heading: texts.movingGiven,
        intro: texts.movingGivenText,
        isDone: true,
      ),
      VerificationState_Ended(differed: true) => _differed(context),
      VerificationState_Ended() => _Over(
        heading: texts.movingEnded,
        intro: texts.movingEndedText,
        onAgain: widget.isNewPhone ? _again : null,
      ),
    };
  }

  Widget _compare(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    final isBusy = _answer.running;
    return StepPage(
      heading: texts.movingCompare,
      intro: texts.movingCompareText,
      actions: [
        UsirButton(
          key: const Key('verify.same'),
          label: texts.movingSame,
          busy: isBusy,
          onPressed: () => _onAnswer(same: true),
        ),
        UsirButton(
          key: const Key('verify.differs'),
          label: texts.movingDiffers,
          rank: ButtonRank.secondary,
          onPressed: isBusy ? null : () => _onAnswer(same: false),
        ),
      ],
      children: [
        EmojiToCompare(emoji: _emoji),
        if (_answer.error case final error?) ErrorNotice(error: error),
      ],
    );
  }

  Widget _differed(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    final isNewPhone = widget.isNewPhone;
    return StepPage(
      heading: texts.movingDiffered,
      actions: [
        if (!isNewPhone)
          UsirButton(
            key: const Key('verify.who'),
            label: texts.movingDifferedGo,
            onPressed: () => closePage(context, false),
          ),
        UsirButton(
          key: const Key('verify.done'),
          label: MaterialLocalizations.of(context).okButtonLabel,
          rank: isNewPhone ? ButtonRank.primary : ButtonRank.plain,
          onPressed: () => closePage(context),
        ),
      ],
      children: [
        NoticeCard(
          tone: Tone.danger,
          text: texts.movingDifferedText,
          announce: true,
        ),
        NoticeCard(
          text: isNewPhone ? texts.movingDifferedNew : texts.movingDifferedOld,
        ),
      ],
    );
  }
}

/// It is over, and there is nothing to look at any more.
class _Over extends StatelessWidget {
  const _Over({
    required this.heading,
    required this.intro,
    this.isDone = false,
    this.onAgain,
  });

  final String heading;
  final String intro;

  /// Whether the new phone has what it needs.
  final bool isDone;

  /// Starts it once more, where that makes sense.
  final VoidCallback? onAgain;

  @override
  Widget build(BuildContext context) => StepPage(
    heading: heading,
    intro: intro,
    actions: [
      if (onAgain != null)
        UsirButton(
          key: const Key('verify.again'),
          label: MovingLocalizations.of(context).movingAgain,
          onPressed: onAgain,
        ),
      UsirButton(
        key: const Key('verify.done'),
        label: isDone
            ? CommonLocalizations.of(context).commonDone
            : MaterialLocalizations.of(context).okButtonLabel,
        rank: onAgain == null ? ButtonRank.primary : ButtonRank.plain,
        onPressed: () => closePage(context),
      ),
    ],
  );
}
