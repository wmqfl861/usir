// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/all_sent.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/follow_link.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../scan/code_scanner.dart';
import 'l10n/moving_localizations.dart';
import 'migration_errors.dart';
import 'migration_page.dart';

/// On the old phone: scans the QR code that the new one shows, and leads to
/// [SendToPhonePage]. Only the camera counts here, never a picture on the
/// phone or a link: whoever sends one is not next to the user
/// (`contracts/formats/links.md`, "当面核对和迁移的页面只用相机"). Open it with
/// `modal: true`. Closes once everything has gone.
class SendPage extends StatefulWidget {
  const SendPage({super.key});

  @override
  State<SendPage> createState() => _SendPageState();
}

class _SendPageState extends State<SendPage> {
  /// Whether it is working on a code.
  bool _isBusy = false;

  Future<void> _onCode(String code) async {
    if (_isBusy) return;
    setState(() => _isBusy = true);
    try {
      await _take(code);
    } finally {
      if (mounted) setState(() => _isBusy = false);
    }
  }

  Future<void> _take(String code) async {
    final texts = MovingLocalizations.of(context);
    final LinkTarget target;
    try {
      target = await CoreScope.of(context)
          .openLink(link: code, entry: const LinkEntry.migrationScan());
    } on UsirError catch (error) {
      if (!mounted) return;
      final (title, text) = switch (error.code) {
        MigrationErrorCodes.otherPhone => (
          texts.movingOtherPhone,
          texts.movingOtherPhoneText,
        ),
        LinkErrorCodes.newerVersion => (
          texts.movingVersions,
          texts.movingVersionsText,
        ),
        LinkErrorCodes.malformed => (
          texts.movingNotCode,
          texts.movingNotCodeText,
        ),
        _ => (errorText(context, error), null),
      };
      return tell(context, title: title, text: text);
    }
    if (!mounted) return;
    if (target case LinkTarget_Migration(:final deviceId)) {
      final isDone = await openPage<bool>(
        context,
        SendToPhonePage(link: code, deviceId: deviceId),
      );
      if (isDone == true && mounted) closePageOf(context);
      return;
    }
    await tell(
      context,
      title: texts.movingNotCode,
      text: texts.movingNotCodeText,
    );
  }

  @override
  Widget build(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    return UsirPage.custom(
      title: texts.movingSend,
      body: ScannerBody(
        scanner: CodeScanner(
          active: !_isBusy,
          onCode: _onCode,
          missingText: texts.movingScanMissing,
        ),
        below: Text(
          texts.movingScanText(texts.movingPhone),
          textAlign: TextAlign.center,
          style: Theme.of(context).textTheme.bodyMedium!
              .copyWith(color: UsirColors.of(context).muted),
        ),
      ),
    );
  }
}

/// On the old phone: says what goes to the phone whose QR code the user has
/// scanned, and what that means, and asks. Then the two connect, on this same
/// page ([MigrationPage]).
///
/// Whoever gets the user to scan their own phone here has everything: that is
/// why it names the lie that they would tell.
class SendToPhonePage extends StatefulWidget {
  const SendToPhonePage({
    super.key,
    required this.link,
    required this.deviceId,
  });

  /// The text of the QR code. It holds a secret.
  final String link;

  /// The identifier of the new phone, which that shows as well.
  final String deviceId;

  @override
  State<SendToPhonePage> createState() => _SendToPhonePageState();
}

class _SendToPhonePageState extends State<SendToPhonePage> {
  bool _isAgreed = false;

  Future<void> _onAgree() async {
    final isOwner = await confirmOwner(
      context,
      reason: MovingLocalizations.of(context).movingSendReason,
    );
    if (!isOwner || !mounted) return;
    AllSent.note(context, null);
    setState(() => _isAgreed = true);
  }

  @override
  Widget build(BuildContext context) {
    if (_isAgreed) {
      final backup = CoreScope.of(context).backup();
      return MigrationPage(
        isNewPhone: false,
        start: () => backup.sendToNewPhone(link: widget.link),
        onMoved: () => AllSent.note(context, widget.deviceId),
      );
    }
    return CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, security) {
        final texts = MovingLocalizations.of(context);
        final isKeyIdentity = security?.keyIdentity ?? false;
        return StepPage(
          heading: texts.movingSendAsk,
          intro: texts.movingSendAskText(isKeyIdentity ? 'key' : 'other'),
          actions: [
            UsirButton(
              key: const Key('send.go'),
              label: texts.movingSendGo,
              onPressed: _onAgree,
            ),
            UsirButton(
              key: const Key('send.cancel'),
              label: MaterialLocalizations.of(context).cancelButtonLabel,
              rank: ButtonRank.secondary,
              onPressed: () => closePage(context, false),
            ),
          ],
          children: [
            Section(
              footer: texts.movingNewPhoneText,
              children: [
                SectionRow(
                  leading: const Icon(Icons.smartphone_outlined),
                  title: texts.movingNewPhone,
                  subtitle: widget.deviceId,
                  isCode: true,
                ),
              ],
            ),
            NoticeCard(
              tone: Tone.warning,
              title: texts.movingSendCalled,
              text: texts.movingSendCalledText,
            ),
          ],
        );
      },
    );
  }
}
