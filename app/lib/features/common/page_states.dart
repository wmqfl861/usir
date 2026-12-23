// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import 'error_text.dart';
import 'l10n/common_localizations.dart';

/// The wait for a page's content. The wheel appears after a moment, so that
/// a page whose content comes at once does not flicker.
class PageLoading extends StatefulWidget {
  const PageLoading({super.key});

  /// How long the page stays empty before the wheel appears.
  static const delay = Duration(milliseconds: 300);

  @override
  State<PageLoading> createState() => _PageLoadingState();
}

class _PageLoadingState extends State<PageLoading> {
  late final Timer _timer;
  bool _shown = false;

  @override
  void initState() {
    super.initState();
    _timer = Timer(PageLoading.delay, () => setState(() => _shown = true));
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => KeepStartScreen(
    child: _shown
        ? Center(
            child: CircularProgressIndicator(
              semanticsLabel: CommonLocalizations.of(context).commonLoading,
            ),
          )
        : const SizedBox.expand(),
  );
}

/// What a page shows when its content could not be loaded: why, and a
/// button that tries again.
class PageError extends StatelessWidget {
  const PageError({super.key, required this.error, this.text, this.onRetry});

  /// What went wrong.
  final UsirError error;

  /// What to tell the user, when the page knows better than [errorText].
  final String? text;

  /// Tries again; without it there is no button.
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) => PagePlaceholder(
    icon: error.kind == ErrorKind.network
        ? Icons.cloud_off_outlined
        : Icons.error_outline,
    title: text ?? errorText(context, error),
    action: onRetry == null
        ? null
        : UsirButton(
            key: const Key('page.retry'),
            label: CommonLocalizations.of(context).commonRetry,
            rank: ButtonRank.secondary,
            expand: false,
            onPressed: onRetry,
          ),
  );
}

/// Why something the user started did not work, on the page where they
/// started it. Screen readers read it out.
class ErrorNotice extends StatelessWidget {
  const ErrorNotice({
    super.key,
    required this.error,
    this.text,
    this.actions = const [],
  });

  /// What went wrong.
  final UsirError error;

  /// What to tell the user, when the page knows better than [errorText].
  final String? text;

  /// What the user can do about it.
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) => NoticeCard(
    tone: Tone.danger,
    text: text ?? errorText(context, error),
    actions: actions,
    announce: true,
  );
}
