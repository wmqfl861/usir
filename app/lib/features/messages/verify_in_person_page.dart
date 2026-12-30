// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/follow_link.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../me/l10n/me_localizations.dart';
import '../me/own_code_page.dart';
import '../scan/code_scanner.dart';
import '../scan/l10n/scan_localizations.dart';
import 'contact_texts.dart';
import 'l10n/messages_localizations.dart';

/// Verifies somebody in person: the user scans the QR code that the other one
/// opens on their own phone in front of them, and the page says what came of
/// it. Open it with `modal: true`.
///
/// Only the camera counts here (`contracts/formats/links.md`,
/// "当面核对和迁移的页面只用相机"): anybody can send a picture of a code. So
/// there is no other way to put one in, and the page says what to look out
/// for, which the camera cannot tell.
class VerifyInPersonPage extends StatefulWidget {
  const VerifyInPersonPage({
    super.key,
    required this.contact,
    this.name,
    this.userId,
    this.onVerified,
    this.onMismatch,
  });

  /// Whose page or chat the user comes from: a code of another account
  /// verifies nobody then. Null when they do not come from anybody's, and
  /// want to know whose account it is.
  final ContactRef? contact;

  /// What the user knows them by.
  final String? name;

  /// Their account, where the app knows it.
  final String? userId;

  /// Gets the account that was verified, as soon as it is.
  final ValueChanged<String>? onVerified;

  /// The code names another identity than the servers show, which the phone
  /// remembers. Called as soon as that is known.
  final VoidCallback? onMismatch;

  @override
  State<VerifyInPersonPage> createState() => _VerifyInPersonPageState();
}

class _VerifyInPersonPageState extends State<VerifyInPersonPage> {
  final _check = UserAction();

  /// The text of the last code, and what came of it: where it leads, or why
  /// it could not be checked. Without either, the page looks for a code.
  String? _code;
  LinkTarget? _found;
  UsirError? _failure;

  String? get _name => nameLine(widget.name);

  @override
  void dispose() {
    _check.dispose();
    super.dispose();
  }

  Future<void> _onCode(String code) async {
    final core = CoreScope.of(context);
    LinkTarget? found;
    await _check.run(
      () async => found = await core.openLink(
        link: code,
        entry: LinkEntry.inPersonScan(contact: widget.contact),
      ),
    );
    if (!mounted) return;
    final failure = _check.error;
    if (_slip(context, found, failure) case (final title, final text)?) {
      _scanAgain();
      return tell(context, title: title, text: text);
    }
    setState(() {
      _code = code;
      _found = found;
      _failure = failure;
    });
    if (found case LinkTarget_VerifiedInPerson(:final userId)) {
      widget.onVerified?.call(userId);
    } else if (failure?.code == ContactErrorCodes.inPersonMismatch) {
      widget.onMismatch?.call();
    }
  }

  /// What to say about a code that names nobody to verify, which means
  /// nothing but that the user has to scan another one.
  static (String, String)? _slip(
    BuildContext context,
    LinkTarget? found,
    UsirError? failure,
  ) {
    final texts = MessagesLocalizations.of(context);
    return switch (found) {
      null when failure?.code == LinkErrorCodes.malformed => (
        ScanLocalizations.of(context).scanMalformedTitle('code'),
        texts.messagesVerifyBrokenText,
      ),
      null ||
      LinkTarget_VerifiedInPerson() ||
      LinkTarget_AnotherAccount() => null,
      LinkTarget_NotHere(kind: LinkKind.user) => (
        texts.messagesVerifyOwn,
        texts.messagesVerifyOwnText,
      ),
      _ => (texts.messagesVerifyOther, texts.messagesVerifyOtherText),
    };
  }

  void _scanAgain() => setState(() {
    _code = null;
    _found = null;
    _failure = null;
  });

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _check,
    builder: (context, _) => switch ((_found, _failure)) {
      (LinkTarget_VerifiedInPerson(:final userId), _) => _verified(userId),
      (LinkTarget_AnotherAccount(:final userId), _) => _another(userId),
      (_, final failure?) => _failed(failure),
      _ => _scanner(),
    },
  );

  Widget _scanner() {
    final texts = MessagesLocalizations.of(context);
    final styles = Theme.of(context).textTheme;
    return UsirPage.custom(
      title: texts.messagesVerifyTitle,
      body: ScannerBody(
        scanner: CodeScanner(
          active: !_check.running,
          onCode: _onCode,
          missingText: texts.messagesVerifyNoCamera,
        ),
        below: Column(
          spacing: Gaps.s,
          children: [
            if (_check.running)
              Semantics(
                liveRegion: true,
                child: ProgressLine(label: texts.messagesVerifyChecking),
              )
            else if (_name case final name?)
              Text(
                texts.messagesVerifyWho(name),
                style: styles.titleMedium,
                textAlign: TextAlign.center,
              ),
            Text(
              texts.messagesVerifyHint,
              style: styles.bodyMedium!.copyWith(
                color: UsirColors.of(context).muted,
              ),
              textAlign: TextAlign.center,
            ),
          ],
        ),
      ),
    );
  }

  Widget _verified(String userId) {
    final texts = MessagesLocalizations.of(context);
    return _Result(
      tone: Tone.success,
      icon: Icons.verified_user_outlined,
      title: switch (_name) {
        null => texts.messagesVerifyDoneNameless,
        final name => texts.messagesVerifyDone(name),
      },
      text: [texts.messagesContactVerifiedText, texts.messagesContactWatch],
      below: [
        // The page that the user came from has it; and names say little, as
        // everybody chooses their own.
        if (widget.contact == null)
          Section(
            children: [CopyRow(title: texts.messagesAccountId, value: userId)],
          ),
        NoticeCard(
          text: texts.messagesVerifyMutual,
          actions: [
            UsirButton(
              key: const Key('verify.ownCode'),
              label: MeLocalizations.of(context).meCode,
              icon: Icons.qr_code_2,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: () => openPage<void>(context, const OwnCodePage()),
            ),
          ],
        ),
      ],
      actions: [_close(CommonLocalizations.of(context).commonDone)],
    );
  }

  Widget _another(String userId) {
    final texts = MessagesLocalizations.of(context);
    return _Result(
      tone: Tone.warning,
      icon: Icons.group_outlined,
      title: texts.messagesVerifyAnother,
      text: [
        switch (_name) {
          null => texts.messagesVerifyAnotherNameless,
          final name => texts.messagesVerifyAnotherText(name),
        },
      ],
      below: [
        Section(
          children: [
            CopyRow(title: texts.messagesVerifyScanned, value: userId),
            if (widget.userId case final opened?)
              CopyRow(title: texts.messagesVerifyOpened, value: opened),
          ],
        ),
        NoticeCard(
          title: texts.messagesVerifyYes,
          text: texts.messagesVerifyYesText,
        ),
        NoticeCard(
          tone: Tone.danger,
          title: texts.messagesVerifyNo,
          text: texts.messagesVerifyNoText,
        ),
      ],
      actions: [_again()],
    );
  }

  Widget _failed(UsirError failure) {
    final texts = MessagesLocalizations.of(context);
    return switch (failure) {
      UsirError(code: ContactErrorCodes.inPersonMismatch) => _Result(
        tone: Tone.danger,
        icon: Icons.gpp_bad_outlined,
        title: texts.messagesVerifyMismatch,
        text: [
          texts.messagesVerifyMismatchText,
          texts.messagesVerifyMismatchAsk,
        ],
        actions: [_again()],
      ),
      UsirError(code: ContactErrorCodes.newerVersion) => _Result(
        tone: Tone.warning,
        icon: Icons.system_update_outlined,
        title: texts.messagesContactUpdateNeeded,
        text: [
          texts.messagesContactUpdateNeededText,
          texts.messagesVerifyUpdateText,
        ],
        actions: [_close(MaterialLocalizations.of(context).okButtonLabel)],
      ),
      UsirError(kind: ErrorKind.notFound) => _Result(
        icon: Icons.person_off_outlined,
        title: texts.messagesVerifyFailed,
        text: [texts.messagesVerifyGone],
        actions: [_close(MaterialLocalizations.of(context).okButtonLabel)],
      ),
      _ => _Result(
        icon: Icons.cloud_off_outlined,
        title: texts.messagesVerifyFailed,
        text: [texts.messagesContactUnknown(errorText(context, failure))],
        actions: [
          UsirButton(
            key: const Key('verify.retry'),
            label: CommonLocalizations.of(context).commonRetry,
            busy: _check.running,
            onPressed: () => _onCode(_code!),
          ),
          _again(rank: ButtonRank.secondary),
        ],
      ),
    };
  }

  Widget _again({ButtonRank rank = ButtonRank.primary}) => UsirButton(
    key: const Key('verify.again'),
    label: MessagesLocalizations.of(context).messagesVerifyAgain,
    rank: rank,
    onPressed: _check.running ? null : _scanAgain,
  );

  Widget _close(String label) => UsirButton(
    key: const Key('verify.done'),
    label: label,
    onPressed: () => closePage(context),
  );
}

/// Opens the [VerifyInPersonPage] from an error that verifying [contact] in
/// person puts an end to.
class VerifyButton extends StatelessWidget {
  const VerifyButton({
    super.key = const Key('verify.open'),
    required this.contact,
    this.name,
    this.userId,
    required this.onVerified,
  });

  /// Whom to verify, as in [VerifyInPersonPage].
  final ContactRef contact;

  /// What the user knows them by.
  final String? name;

  /// Their account, where the app knows it.
  final String? userId;

  /// They are verified now.
  final VoidCallback onVerified;

  @override
  Widget build(BuildContext context) => UsirButton(
    label: MessagesLocalizations.of(context).messagesVerify,
    rank: ButtonRank.plain,
    expand: false,
    onPressed: () => openPage<void>(
      context,
      VerifyInPersonPage(
        contact: contact,
        name: name,
        userId: userId,
        onVerified: (_) => onVerified(),
      ),
      modal: true,
    ),
  );
}

/// What came of a code, for the user to see at a glance while somebody stands
/// in front of them.
class _Result extends StatelessWidget {
  const _Result({
    this.tone,
    required this.icon,
    required this.title,
    required this.text,
    this.below = const [],
    required this.actions,
  });

  /// How good or bad it is.
  final Tone? tone;

  /// A picture of it.
  final IconData icon;

  /// The point of it.
  final String title;

  /// What it means, one paragraph each.
  final List<String> text;

  /// What else there is to see, below [text].
  final List<Widget> below;

  /// The buttons, the most important first.
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final styles = Theme.of(context).textTheme;
    return UsirPage(
      title: MessagesLocalizations.of(context).messagesVerifyTitle,
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Gaps.m,
          children: [
            Icon(icon, size: 64, color: tone?.ink(colors) ?? colors.outline),
            Semantics(
              header: true,
              liveRegion: true,
              child: Text(
                title,
                style: styles.headlineSmall,
                textAlign: TextAlign.center,
              ),
            ),
            for (final text in text) Text(text, style: styles.bodyLarge),
          ],
        ),
        ...below,
        Column(spacing: Gaps.s, children: actions),
      ],
    );
  }
}
