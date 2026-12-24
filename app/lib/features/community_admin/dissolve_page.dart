// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../communities/l10n/communities_localizations.dart';
import 'closing_page.dart';
import 'l10n/community_admin_localizations.dart';
import 'setting_page.dart';

/// Lets the owner of a community dissolve it, once they have said that they
/// know what that means. Then the page closes with true.
class DissolvePage extends StatefulWidget {
  const DissolvePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<DissolvePage> createState() => _DissolvePageState();
}

class _DissolvePageState extends State<DissolvePage> {
  bool _knows = false;

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return SettingPage(
      communityId: widget.communityId,
      title: texts.adminDissolve,
      needs: CommunityAction.dissolve,
      part: CommunityPart.dissolution,
      builder: (context, community, {required locked}) => [
        NoticeCard(
          tone: Tone.danger,
          title: texts.adminDissolveOver,
          text: texts.adminDissolveText,
        ),
        // Whoever wants to appeal must not end it first.
        if (community.dissolvesAtMs != null)
          NoticeCard(
            key: const Key('dissolve.closing'),
            tone: Tone.warning,
            title: CommunitiesLocalizations.of(context).communitiesClosing,
            text: texts.adminDissolveAppeal,
            actions: [
              UsirButton(
                key: const Key('dissolve.why'),
                label: CommunitiesLocalizations.of(context)
                    .communitiesClosingWhy,
                rank: ButtonRank.plain,
                expand: false,
                onPressed: whyClosing(context, community),
              ),
            ],
          ),
        Section(
          children: [
            CheckRow(
              key: const Key('dissolve.know'),
              title: texts.adminDissolveKnow,
              value: _knows,
              onChanged: locked
                  ? null
                  : (knows) => setState(() => _knows = knows),
            ),
          ],
        ),
      ],
      actions: (context, community) => [
        SettingAction(
          name: 'dissolve',
          label: texts.adminDissolve,
          danger: true,
          changes: [if (_knows) const CommunityChange.dissolve()],
          done: CommunitiesLocalizations.of(context).communitiesDissolved,
        ),
      ],
    );
  }
}
