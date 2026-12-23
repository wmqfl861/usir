// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../communities/l10n/communities_localizations.dart';
import '../communities/retention.dart';
import 'l10n/community_admin_localizations.dart';
import 'setting_page.dart';

/// Lets the owner of a community change how long its server keeps the chat
/// messages. That is the server of the owner's own account.
class RetentionPage extends StatefulWidget {
  const RetentionPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<RetentionPage> createState() => _RetentionPageState();
}

class _RetentionPageState extends State<RetentionPage> {
  /// What the user chose; null until then.
  int? _chosen;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().server(),
    builder: (context, server) =>
        _page(context, server?.retention ?? const ServerRetention()),
  );

  Widget _page(BuildContext context, ServerRetention server) {
    final texts = CommunityAdminLocalizations.of(context);
    return SettingPage(
      communityId: widget.communityId,
      title: CommunitiesLocalizations.of(context).communitiesRetention,
      needs: CommunityAction.changeRetention,
      part: CommunityPart.settings,
      builder: (context, community, {required locked}) {
        final current = community.settings?.retentionDays;
        return [
          NoticeCard(text: texts.adminRetentionText),
          RetentionChoice(
            choices: retentionChoices(server, current: current),
            days: _chosen ?? current,
            onChange: locked ? null : (days) => setState(() => _chosen = days),
          ),
          if (server.communityDaysMin == null ||
              server.communityDaysMax == null)
            NoticeCard(tone: Tone.warning, text: texts.adminRetentionUnknown),
        ];
      },
      actions: (context, community) {
        final current = community.settings?.retentionDays;
        final chosen = _chosen;
        return [
          SettingAction(
            name: 'save',
            label: CommunitiesLocalizations.of(context).communitiesSave,
            changes: [
              if (chosen != null && chosen != current)
                CommunityChange.retention(days: chosen),
            ],
            ask: chosen == null || current == null || chosen > current
                ? null
                : () => confirm(
                    context,
                    title: texts.adminRetentionSure(chosen),
                    text: texts.adminRetentionSureText,
                    confirmLabel: texts.adminRetentionShorter,
                    danger: true,
                  ),
            done: texts.adminSaved,
          ),
        ];
      },
    );
  }
}
