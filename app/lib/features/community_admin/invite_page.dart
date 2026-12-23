// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/follow_link.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/community_value.dart';
import '../scan/code_scanner.dart';
import '../scan/l10n/scan_localizations.dart';
import 'admin_page.dart';
import 'invite_person_page.dart';
import 'l10n/community_admin_localizations.dart';

/// Finds whom to invite into a community: by the QR code of their account,
/// or by its link.
class InvitePage extends StatefulWidget {
  const InvitePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<InvitePage> createState() => _InvitePageState();
}

class _InvitePageState extends State<InvitePage> {
  /// Whether it is working on a text.
  bool _busy = false;

  Future<void> _find(String text, LinkEntry entry) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await _open(text, entry);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _open(String text, LinkEntry entry) async {
    final texts = CommunityAdminLocalizations.of(context);
    final scan = ScanLocalizations.of(context);
    final from = entry is LinkEntry_Scan ? 'code' : 'link';
    final LinkTarget target;
    try {
      target = await CoreScope.of(context).openLink(link: text, entry: entry);
    } on UsirError catch (error) {
      if (!mounted) return;
      final malformed = error.code == LinkErrorCodes.malformed;
      return tell(
        context,
        title: malformed
            ? scan.scanMalformedTitle(from)
            : errorText(context, error),
        text: malformed ? scan.scanMalformedText : null,
      );
    }
    if (!mounted) return;
    await switch (target) {
      LinkTarget_User() => openPage<void>(
        context,
        InvitePersonPage(
          communityId: widget.communityId,
          link: text,
          target: target,
        ),
      ),
      _ => tell(
        context,
        title: texts.adminInviteOther(from),
        text: texts.adminInviteOtherText,
      ),
    };
  }

  Future<void> _onPaste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    if (!mounted) return;
    final text = data?.text ?? '';
    if (text.trim().isEmpty) {
      toast(context, ScanLocalizations.of(context).scanNothingToPaste);
      return;
    }
    await _find(text, const LinkEntry.paste());
  }

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: widget.communityId,
    membersOnly: true,
    builder: (context, community) {
      final texts = CommunityAdminLocalizations.of(context);
      return AdminPage.custom(
        community: community,
        title: texts.adminInvite,
        body: community.actions.contains(CommunityAction.invite)
            ? _scanner(context)
            : PagePlaceholder(
                icon: Icons.person_add_disabled_outlined,
                title: texts.adminInviteOff,
                text: texts.adminInviteOffText,
              ),
      );
    },
  );

  Widget _scanner(BuildContext context) => ScannerBody(
    scanner: CodeScanner(
      active: !_busy,
      onCode: (text) => _find(text, const LinkEntry.scan()),
    ),
    below: Column(
      spacing: Gaps.m,
      children: [
        Text(
          CommunityAdminLocalizations.of(context).adminInviteHint,
          textAlign: TextAlign.center,
          style: Theme.of(context).textTheme.bodyMedium!
              .copyWith(color: UsirColors.of(context).muted),
        ),
        UsirButton(
          key: const Key('invite.paste'),
          label: ScanLocalizations.of(context).scanPaste,
          icon: Icons.content_paste,
          rank: ButtonRank.secondary,
          expand: false,
          onPressed: _onPaste,
        ),
      ],
    ),
  );
}
