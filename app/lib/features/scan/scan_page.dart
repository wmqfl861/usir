// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../design/design.dart';
import '../../shell/follow_link.dart';
import '../../shell/navigation.dart';
import '../me/l10n/me_localizations.dart';
import '../me/own_code_page.dart';
import 'code_scanner.dart';
import 'l10n/scan_localizations.dart';

/// Scans a QR code, or takes a link from the clipboard, and goes where it
/// leads ([followLink]). Open it with `modal: true`.
///
/// It verifies nobody: that is done on the page for verifying a contact in
/// person, which has a [CodeScanner] of its own.
class ScanPage extends StatefulWidget {
  const ScanPage({super.key});

  @override
  State<ScanPage> createState() => _ScanPageState();
}

/// Opens the [ScanPage], from the bar at the top of a tab.
class ScanButton extends StatelessWidget {
  const ScanButton({super.key = const Key('scan.open'), required this.enabled});

  /// Whether what a code leads to can be of use now.
  final bool enabled;

  @override
  Widget build(BuildContext context) => IconButton(
    tooltip: ScanLocalizations.of(context).scanTitle,
    icon: const Icon(Icons.qr_code_scanner),
    onPressed: enabled
        ? () => openPage<void>(context, const ScanPage(), modal: true)
        : null,
  );
}

class _ScanPageState extends State<ScanPage> {
  /// Whether it is working on a text.
  bool _busy = false;

  Future<void> _follow(String text, LinkEntry entry) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await followLink(context, link: text, entry: entry, replace: true);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _paste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    if (!mounted) return;
    final text = data?.text ?? '';
    if (text.trim().isEmpty) {
      toast(context, ScanLocalizations.of(context).scanNothingToPaste);
      return;
    }
    await _follow(text, const LinkEntry.paste());
  }

  @override
  Widget build(BuildContext context) {
    final texts = ScanLocalizations.of(context);
    return UsirPage.custom(
      title: texts.scanTitle,
      body: LayoutBuilder(
        builder: (context, space) => Column(
          children: [
            Expanded(
              child: CodeScanner(
                active: !_busy,
                onCode: (text) => _follow(text, const LinkEntry.scan()),
              ),
            ),
            ConstrainedBox(
              // Large texts scroll instead of pushing out the picture.
              constraints: BoxConstraints(maxHeight: space.maxHeight / 2),
              child: SingleChildScrollView(
                padding: EdgeInsets.fromLTRB(
                  Gaps.l,
                  Gaps.l,
                  Gaps.l,
                  Gaps.l + MediaQuery.paddingOf(context).bottom,
                ),
                child: Column(
                  spacing: Gaps.m,
                  children: [
                    Text(
                      texts.scanHint,
                      textAlign: TextAlign.center,
                      style: Theme.of(context).textTheme.bodyMedium!
                          .copyWith(color: UsirColors.of(context).muted),
                    ),
                    Wrap(
                      alignment: WrapAlignment.center,
                      spacing: Gaps.m,
                      runSpacing: Gaps.s,
                      children: [
                        UsirButton(
                          key: const Key('scan.paste'),
                          label: texts.scanPaste,
                          icon: Icons.content_paste,
                          rank: ButtonRank.secondary,
                          expand: false,
                          onPressed: _paste,
                        ),
                        UsirButton(
                          key: const Key('scan.ownCode'),
                          label: MeLocalizations.of(context).meCode,
                          icon: Icons.qr_code_2,
                          rank: ButtonRank.secondary,
                          expand: false,
                          onPressed: () =>
                              replacePage<void>(context, const OwnCodePage()),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
