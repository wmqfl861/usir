// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../account/server_facts.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';

/// What the app knows about the server of the account: how long it keeps
/// messages, and how much an account and a community can have there.
class OwnServerPage extends StatelessWidget {
  const OwnServerPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return CoreValue(
      stream: (core) => core.settings().server(),
      builder: (context, server) => server == null
          ? UsirPage.custom(
              title: texts.meServer,
              body: PagePlaceholder(
                icon: Icons.dns_outlined,
                title: texts.meServerUnknown,
              ),
            )
          : UsirPage(
              title: texts.meServer,
              children: [
                Section(
                  children: [
                    CopyRow(
                      title: texts.meServerName,
                      value: server.serverName,
                    ),
                  ],
                ),
                ServerFacts(server: server),
                ?_limits(context, server),
              ],
            ),
    );
  }

  /// The limits that the server has said.
  static Widget? _limits(BuildContext context, ServerInfo server) {
    final texts = MeLocalizations.of(context);
    final ServerLimits(
      :ownedCommunities,
      :joinedCommunities,
      :members,
      :channels,
      :fileBytes,
    ) = server.limits;
    final relayFile = server.relayAvailable ? server.relayMaxFileBytes : null;
    final rows = [
      if (ownedCommunities != null)
        SectionRow(
          title: texts.meServerOwned,
          value: texts.meServerCount(ownedCommunities),
        ),
      if (joinedCommunities != null)
        SectionRow(
          title: texts.meServerJoined,
          value: texts.meServerCount(joinedCommunities),
        ),
      if (members != null)
        SectionRow(
          title: texts.meServerMembers,
          value: texts.meServerPeople(members),
        ),
      if (channels != null)
        SectionRow(
          title: texts.meServerChannels,
          value: texts.meServerCount(channels),
        ),
      if (fileBytes != null)
        SectionRow(
          title: texts.meServerFile,
          value: texts.meServerSize(byteSize(context, fileBytes)),
        ),
      if (relayFile != null)
        SectionRow(
          title: texts.meServerRelayFile,
          value: texts.meServerSize(byteSize(context, relayFile)),
        ),
    ];
    if (rows.isEmpty) return null;
    return CoreValue<SecurityState>(
      stream: (core) => core.security().securityState(),
      builder: (context, security) => Section(
        title: texts.meServerLimits,
        footer: security?.keyIdentity ?? false ? texts.meServerNewKey : null,
        children: rows,
      ),
    );
  }
}
