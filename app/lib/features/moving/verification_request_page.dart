// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../security/l10n/security_localizations.dart';
import 'l10n/moving_localizations.dart';
import 'verify_phones_page.dart';

/// Another phone has logged in to the account and asks this one for the
/// encryption keys, with which it can read everything: the user says whether
/// it is them before the two phones show anything. `NewPhoneStrip` opens it.
///
/// Closes with false when it is not them, or they want to see who it is.
class VerificationRequestPage extends StatefulWidget {
  const VerificationRequestPage({super.key, required this.request});

  /// What the other phone asks for.
  final VerificationRequest request;

  @override
  State<VerificationRequestPage> createState() =>
      _VerificationRequestPageState();
}

class _VerificationRequestPageState extends State<VerificationRequestPage> {
  final _decline = UserAction();

  /// Whether the user has said that it is them. The two phones then show the
  /// emoji on this same page.
  bool _isUser = false;

  @override
  void dispose() {
    _decline.dispose();
    super.dispose();
  }

  Future<void> _onUser() async {
    final isOwner = await confirmOwner(
      context,
      reason: MovingLocalizations.of(context).movingGive,
    );
    if (isOwner && mounted) setState(() => _isUser = true);
  }

  Future<void> _onStranger() async {
    final security = CoreScope.of(context).security();
    // The other phone may go on waiting when this fails; to log it out is
    // what counts, and comes next.
    await _decline.run(
      () => security.declineVerification(requestId: widget.request.requestId),
    );
    if (mounted) closePageOf(context, false);
  }

  @override
  Widget build(BuildContext context) {
    final id = widget.request.requestId;
    if (_isUser) {
      final security = CoreScope.of(context).security();
      return VerifyPhonesPage(
        isNewPhone: false,
        start: () => security.acceptVerification(requestId: id),
      );
    }
    return ListenableBuilder(
      listenable: _decline,
      builder: (context, _) => CoreValue(
        stream: (core) => core.security().verificationRequests(),
        builder: (context, requests) {
          final waits = requests?.any((one) => one.requestId == id) ?? true;
          return waits || _decline.running ? _ask(context) : _gone(context);
        },
      ),
    );
  }

  Widget _ask(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    final securityTexts = SecurityLocalizations.of(context);
    final isBusy = _decline.running;
    return StepPage(
      heading: texts.movingAsked,
      intro: texts.movingAskedText,
      actions: [
        UsirButton(
          key: const Key('request.me'),
          label: texts.movingMe,
          onPressed: isBusy ? null : _onUser,
        ),
        UsirButton(
          key: const Key('request.notMe'),
          label: texts.movingNotMe,
          rank: ButtonRank.secondary,
          danger: true,
          busy: isBusy,
          onPressed: _onStranger,
        ),
      ],
      children: [
        Section(
          footer: securityTexts.securityNewPhoneNameNote,
          children: [
            SectionRow(
              leading: const Icon(Icons.smartphone_outlined),
              title:
                  nameLine(widget.request.deviceName) ??
                  securityTexts.securityDeviceNoName,
            ),
          ],
        ),
        NoticeCard(
          tone: Tone.warning,
          title: texts.movingAskedCalled,
          text: texts.movingAskedCalledText(texts.movingNotMe),
        ),
      ],
    );
  }

  Widget _gone(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    return StepPage(
      heading: texts.movingAskedGone,
      intro: texts.movingAskedGoneText,
      actions: [
        UsirButton(
          key: const Key('request.done'),
          label: MaterialLocalizations.of(context).okButtonLabel,
          onPressed: () => closePage(context),
        ),
      ],
    );
  }
}
