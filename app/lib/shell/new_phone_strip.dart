// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../design/design.dart';
import '../features/security/l10n/security_localizations.dart';
import '../features/security/new_phone_page.dart';
import 'core_values.dart';
import 'navigation.dart';

/// Says above every page that another phone is logging in to the account, for
/// as long as it is: the account goes there once that is done, so a user who
/// is not doing it has to hear of it wherever they are. A tap opens
/// [NewPhonePage], which says the same, and then this makes room.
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
  bool _isOpen = false;

  Future<void> _open() async {
    if (_isOpen) return;
    setState(() => _isOpen = true);
    await openPage<void>(
      widget.navigator.currentContext!,
      const NewPhonePage(),
    );
    if (mounted) setState(() => _isOpen = false);
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) {
      final isShown = session?.newPhone != null && !_isOpen;
      return Column(
        children: [
          if (isShown) _strip(context) else const SizedBox.shrink(),
          // Always in the same place, so that the pages stay as they are.
          Expanded(
            child: MediaQuery.removePadding(
              context: context,
              removeTop: isShown,
              child: widget.child,
            ),
          ),
        ],
      );
    },
  );

  Widget _strip(BuildContext context) => AnnotatedRegion<SystemUiOverlayStyle>(
    value: switch (Theme.of(context).brightness) {
      Brightness.light => SystemUiOverlayStyle.dark,
      Brightness.dark => SystemUiOverlayStyle.light,
    },
    child: ColoredBox(
      color: Tone.danger.panel(UsirColors.of(context)),
      child: SafeArea(
        bottom: false,
        child: StatusBanner(
          key: const Key('newPhone.strip'),
          tone: Tone.danger,
          text: SecurityLocalizations.of(context).securityNewPhoneStrip,
          onTap: _open,
        ),
      ),
    ),
  );
}
