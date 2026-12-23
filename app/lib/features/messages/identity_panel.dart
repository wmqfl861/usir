// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'contact_texts.dart';
import 'l10n/messages_localizations.dart';
import 'verify_in_person_page.dart';

/// What this phone finds out about the identity of [contact], and what the
/// user can do when it is not certain who that is.
///
/// It asks the servers when it appears, which tells them that this phone
/// looks at the account. So it belongs on a page that the user opened for
/// one person, and never into a list.
class IdentityPanel extends StatefulWidget {
  const IdentityPanel({
    super.key,
    required this.contact,
    this.name,
    this.link,
    this.onConfirmed,
    this.below,
  });

  /// Whose identity.
  final ContactRef contact;

  /// What the user knows them by.
  final String? name;

  /// The link or the content of the QR code that the user came from. What
  /// it names is compared with what the servers show.
  final String? link;

  /// The user confirmed the identity or verified it in person, and messages
  /// go to it now, which they did not before.
  final VoidCallback? onConfirmed;

  /// Builds what depends on the identity, below what there is to say about
  /// it.
  final Widget? Function(BuildContext context, ContactIdentity identity)? below;

  /// How long the page waits before it looks again at a contact who is
  /// changing their key.
  static const lookAgainAfter = Duration(minutes: 1);

  @override
  State<IdentityPanel> createState() => _IdentityPanelState();
}

class _IdentityPanelState extends State<IdentityPanel> {
  final _look = UserAction();
  final _confirm = UserAction();
  ContactIdentity? _identity;
  Timer? _again;
  bool _asked = false;

  /// The code that the user scanned in person, when it named another identity
  /// than the servers show. What the page says keeps comparing with it, or
  /// it would go back to saying that nothing looks wrong.
  String? _scanned;

  /// What to compare with what the servers show.
  String? get _link => _scanned ?? widget.link;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_asked) return;
    _asked = true;
    _lookUp();
  }

  @override
  void dispose() {
    _again?.cancel();
    _look.dispose();
    _confirm.dispose();
    super.dispose();
  }

  /// Asks for the identity. What the page shows stays until the answer is
  /// there.
  Future<void> _lookUp() async {
    _again?.cancel();
    final security = CoreScope.of(context).security();
    ContactIdentity? found;
    await _look.run(
      () async => found = await security.contactIdentity(
        contact: widget.contact,
        link: _link,
      ),
    );
    if (!mounted) return;
    final identity = found ?? _identity;
    setState(() => _identity = identity);
    if (identity?.state is ContactIdentityState_Updating) {
      _again = Timer(IdentityPanel.lookAgainAfter, _lookUp);
    }
  }

  Future<void> _onConfirm(String shown) async {
    final texts = MessagesLocalizations.of(context);
    final security = CoreScope.of(context).security();
    final sure = await confirm(
      context,
      title: texts.messagesContactConfirmTitle,
      text: texts.messagesContactConfirmText,
      confirmLabel: texts.messagesContactConfirm,
    );
    if (!sure || !mounted) return;
    ContactIdentity? now;
    final confirmed = await _confirm.run(
      () async => now = await security.confirmContact(
        contact: widget.contact,
        shown: shown,
      ),
    );
    if (!mounted) return;
    if (!confirmed) {
      switch (_confirm.error?.code) {
        // What the page shows is not so any more.
        case ContactErrorCodes.checkChanged || ContactErrorCodes.notConfirmable:
          await _lookUpAnew();
      }
      return;
    }
    toast(context, texts.messagesContactConfirmed);
    if (_link == null) {
      setState(() => _identity = now);
    } else {
      // The answer does not say whether the link fits.
      await _lookUpAnew();
      if (!mounted) return;
    }
    if (_identity?.reachable ?? false) widget.onConfirmed?.call();
  }

  /// Opens the page for scanning the code on the phone of the contact, of
  /// whom this page shows [identity]. What comes of it shows here behind that
  /// page already.
  Future<void> _onVerify(ContactIdentity identity) async {
    var verified = false;
    void lookUpWith(String? scanned) {
      if (!mounted) return;
      _scanned = scanned;
      _confirm.clear();
      _lookUpAnew();
    }

    await openPage<void>(
      context,
      VerifyInPersonPage(
        contact: widget.contact,
        name: widget.name,
        userId: identity.userId,
        onVerified: (_) {
          verified = true;
          lookUpWith(null);
        },
        onMismatch: lookUpWith,
      ),
      modal: true,
    );
    if (verified && !identity.reachable && mounted) widget.onConfirmed?.call();
  }

  /// Forgets what the page shows and asks again.
  Future<void> _lookUpAnew() {
    setState(() => _identity = null);
    return _lookUp();
  }

  /// Whether verifying them in person is the first thing to do about
  /// [identity], and not only something for when the user meets them anyway.
  static bool _isBestWayOn(ContactIdentity identity) =>
      !identity.reachable || identity.linkMismatch;

  Widget _verifyButton(ContactIdentity identity, ButtonRank rank) => UsirButton(
    key: const Key('contact.verify'),
    label: MessagesLocalizations.of(context).messagesVerify,
    icon: Icons.qr_code_scanner,
    rank: rank,
    onPressed: _confirm.running ? null : () => _onVerify(identity),
  );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_look, _confirm]),
    builder: (context, _) {
      final identity = _identity;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.l,
        children: [
          if (_confirm.error case final error?)
            ErrorNotice(error: error, text: contactErrorText(context, error)),
          if (identity != null) ...[
            for (final remark in identity.remarks(
              context,
              scanned: _scanned != null,
            ))
              _Remark(remark),
            if (identity.detail case final detail? when !identity.reachable)
              _Detail(detail),
            if (identity.verifiable && _isBestWayOn(identity))
              _verifyButton(identity, ButtonRank.primary),
            if (identity.shown case final shown?)
              UsirButton(
                key: const Key('contact.confirm'),
                label: MessagesLocalizations.of(context).messagesContactConfirm,
                rank: ButtonRank.secondary,
                busy: _confirm.running,
                onPressed: () => _onConfirm(shown),
              ),
            ?widget.below?.call(context, identity),
            if (identity.verifiable && !_isBestWayOn(identity))
              _verifyButton(identity, ButtonRank.secondary),
          ] else if (_look.error case final error?)
            ErrorNotice(
              error: error,
              text: contactErrorText(context, error),
              actions: [
                UsirButton(
                  key: const Key('contact.retry'),
                  label: CommonLocalizations.of(context).commonRetry,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: _lookUp,
                ),
              ],
            )
          else
            const SizedBox(height: 120, child: PageLoading()),
        ],
      );
    },
  );
}

class _Remark extends StatelessWidget {
  _Remark(this.remark) : super(key: Key('contact.${remark.id}'));

  final IdentityRemark remark;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: Gaps.m,
    children: [
      NoticeCard(tone: remark.tone, title: remark.title, text: remark.text),
      for (final advice in remark.advice)
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: Gaps.m),
          child: Text(advice, style: Theme.of(context).textTheme.bodyMedium),
        ),
    ],
  );
}

/// The identifier of what is wrong, for whoever helps the user.
class _Detail extends StatelessWidget {
  const _Detail(this.detail);

  final String detail;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: Gaps.m),
    child: Text(
      MessagesLocalizations.of(context).messagesContactDetail(detail),
      style: Theme.of(context).textTheme.bodySmall!
          .copyWith(color: UsirColors.of(context).muted),
    ),
  );
}
