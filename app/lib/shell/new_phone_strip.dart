// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/security.dart';
import '../design/design.dart';
import '../features/moving/l10n/moving_localizations.dart';
import '../features/moving/verification_request_page.dart';
import '../features/security/devices_page.dart';
import '../features/security/l10n/security_localizations.dart';
import '../features/security/new_phone_page.dart';
import 'all_sent.dart';
import 'core_values.dart';
import 'navigation.dart';

/// Says above every page that another phone is logging in to the account, for
/// as long as it is: the account goes there once that is done, so a user who
/// is not doing it has to hear of it wherever they are. When that phone asks
/// this one for the encryption keys, it says that instead, and the user who
/// is doing it finds here where to go on. The same once that phone has got
/// everything from this one ([AllSent]).
///
/// A tap opens [NewPhonePage] or [VerificationRequestPage], which say the
/// same, and then this makes room. It also does while the keyboard leaves
/// hardly any to the pages.
///
/// It goes around the navigator and inside the app lock.
class NewPhoneStrip extends StatefulWidget {
  const NewPhoneStrip({
    super.key,
    required this.navigator,
    required this.child,
  });

  /// The navigator in [child], with all pages and dialogs.
  final GlobalKey<NavigatorState> navigator;

  /// The pages.
  final Widget child;

  @override
  State<NewPhoneStrip> createState() => _NewPhoneStripState();
}

class _NewPhoneStripState extends State<NewPhoneStrip> {
  /// Whether a [NewPhonePage] is open.
  bool _isPhoneOpen = false;

  /// Whether a [VerificationRequestPage] is open, perhaps above that.
  bool _isRequestOpen = false;

  Future<void> _openPhone() async {
    if (_isPhoneOpen) return;
    setState(() => _isPhoneOpen = true);
    await openPage<void>(
      widget.navigator.currentContext!,
      const NewPhonePage(),
    );
    if (mounted) setState(() => _isPhoneOpen = false);
  }

  Future<void> _openRequest(
    VerificationRequest request, {
    required bool isTakeover,
  }) async {
    if (_isRequestOpen) return;
    setState(() => _isRequestOpen = true);
    final navigator = widget.navigator.currentContext!;
    final isUser = await openPage<bool>(
      navigator,
      VerificationRequestPage(request: request),
    );
    if (!mounted) return;
    setState(() => _isRequestOpen = false);
    if (isUser != false || !navigator.mounted) return;
    // How the user keeps out whoever it is.
    if (isTakeover) {
      await _openPhone();
    } else {
      await openPage<void>(navigator, const DevicesPage());
    }
  }

  /// The height above the keyboard.
  static double _heightOf(BuildContext context) =>
      MediaQuery.sizeOf(context).height -
      MediaQuery.viewInsetsOf(context).bottom;

  /// From which height on there is room for the strip, the title bar and what
  /// the user is writing.
  static const double _enough = 5 * minTapHeight;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => CoreValue(
      stream: (core) => core.security().verificationRequests(),
      builder: (context, requests) {
        final strip = _isRequestOpen || _heightOf(context) < _enough
            ? null
            : _strip(context, session, requests);
        return Column(
          children: [
            strip ?? const SizedBox.shrink(),
            // Always in the same place, so that the pages stay as they are.
            Expanded(
              child: MediaQuery.removePadding(
                context: context,
                removeTop: strip != null,
                // A page hides from screen readers what is below it, and
                // would do so with the strip as well.
                child: Semantics(container: true, child: widget.child),
              ),
            ),
          ],
        );
      },
    ),
  );

  /// What there is to say, if anything.
  Widget? _strip(
    BuildContext context,
    SessionState? session,
    List<VerificationRequest>? requests,
  ) {
    final isTakeover = session?.newPhone != null;
    // The last one counts: a phone that has asked before asks anew when the
    // user starts over there.
    if (requests?.lastOrNull case final request?) {
      return _banner(
        context,
        key: const Key('newPhone.request'),
        text: MovingLocalizations.of(context).movingAskedStrip,
        onTap: () => _openRequest(request, isTakeover: isTakeover),
      );
    }
    if (!isTakeover || _isPhoneOpen) return null;
    final movingTexts = MovingLocalizations.of(context);
    final isAllSent = AllSent.of(context);
    return _banner(
      context,
      key: const Key('newPhone.strip'),
      tone: isAllSent ? Tone.info : Tone.danger,
      text: isAllSent
          ? movingTexts.movingAllSentStrip(movingTexts.movingStart)
          : SecurityLocalizations.of(context).securityNewPhoneStrip,
      onTap: _openPhone,
    );
  }

  static Widget _banner(
    BuildContext context, {
    required Key key,
    Tone tone = Tone.danger,
    required String text,
    required VoidCallback onTap,
  }) => ColoredBox(
    color: tone.panel(UsirColors.of(context)),
    child: SafeArea(
      bottom: false,
      child: ConstrainedBox(
        // The pages below have banners of their own.
        constraints: BoxConstraints(maxHeight: _heightOf(context) / 4),
        child: StatusBanner(key: key, tone: tone, text: text, onTap: onTap),
      ),
    ),
  );
}
