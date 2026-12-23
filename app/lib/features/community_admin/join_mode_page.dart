// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../communities/community_texts.dart';
import '../communities/l10n/communities_localizations.dart';
import 'l10n/community_admin_localizations.dart';
import 'setting_page.dart';

/// Lets the owner of a community change how people join it, and says before
/// that what comes of it: encryption cannot be turned off again.
class JoinModePage extends StatefulWidget {
  const JoinModePage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<JoinModePage> createState() => _JoinModePageState();
}

class _JoinModePageState extends State<JoinModePage> {
  /// What the user chose; null until then.
  JoinMode? _chosen;

  /// What comes of [mode] in [community] besides who can join.
  List<String> _consequences(
    BuildContext context,
    CommunityView community,
    JoinMode mode,
  ) {
    final texts = CommunityAdminLocalizations.of(context);
    final forInvited = mode == JoinMode.invite;
    return [
      if (community.joinMode == JoinMode.open) texts.adminModeEncrypts,
      if (forInvited && (community.settings?.listing?.listed ?? false))
        texts.adminModeUnlists,
      if (forInvited && community.applications > 0)
        texts.adminModeApplications(community.applications),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return SettingPage(
      communityId: widget.communityId,
      title: CommunitiesLocalizations.of(context).communitiesJoinMode,
      needs: CommunityAction.changeJoinMode,
      part: CommunityPart.settings,
      builder: (context, community, {required locked}) {
        final open = community.joinMode == JoinMode.open;
        return [
          Section(
            footer: open ? texts.adminModeOneWay : texts.adminModeStays,
            children: [
              for (final mode in JoinMode.values)
                if (open || mode != JoinMode.open)
                  ChoiceRow(
                    key: Key('mode.${mode.name}'),
                    leading: Icon(mode.icon),
                    title: mode.label(context),
                    subtitle: mode.text(context),
                    selected: mode == (_chosen ?? community.joinMode),
                    onTap: locked ? null : () => setState(() => _chosen = mode),
                  ),
            ],
          ),
        ];
      },
      actions: (context, community) {
        final chosen = _chosen;
        final changes = chosen != null && chosen != community.joinMode;
        final consequences = changes
            ? _consequences(context, community, chosen)
            : const <String>[];
        return [
          SettingAction(
            name: 'save',
            label: CommunitiesLocalizations.of(context).communitiesSave,
            changes: [if (changes) CommunityChange.joinMode(joinMode: chosen)],
            ask: consequences.isEmpty
                ? null
                : () => confirm(
                    context,
                    title: texts.adminModeSure(chosen!.label(context)),
                    text: consequences.join('\n\n'),
                    confirmLabel: texts.adminModeChange,
                    danger: true,
                  ),
            done: texts.adminSaved,
          ),
        ];
      },
    );
  }
}
