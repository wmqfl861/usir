// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/navigation.dart';
import '../../shell/website.dart';
import '../account/operator_contact.dart';
import '../common/common.dart';
import '../community_admin/admin_page.dart';
import '../reports/why_operator.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';

/// Opens why the operator of its server deleted [message] of the user in
/// [community]. The page that shows it has [conversation] open, its channel.
void openWhyDeleted(
  BuildContext context, {
  required CommunityView community,
  required Conversation conversation,
  required MessageView message,
}) => unawaited(
  openPage<void>(
    context,
    DeletionPage(
      communityId: community.communityId,
      conversation: conversation,
      message: message,
    ),
  ),
);

/// Why the operator of a community's server deleted what the user sent there,
/// and what they can do about it.
class DeletionPage extends StatelessWidget {
  const DeletionPage({
    super.key,
    required this.communityId,
    required this.conversation,
    required this.message,
  });

  /// The community.
  final String communityId;

  /// The channel, which is open for as long as this page is there.
  final Conversation conversation;

  /// The message, or what is left of it.
  final MessageView message;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    builder: (context, community) {
      final texts = CommunitiesLocalizations.of(context);
      final server = community.serverName;
      final sentAt = fullTime(
        context,
        DateTime.fromMillisecondsSinceEpoch(message.sentAtMs),
      );
      return AdminPage(
        community: community,
        title: texts.communitiesDeletionTitle,
        whileClosing: true,
        children: [
          NoticeCard(
            tone: Tone.warning,
            title: texts.communitiesDeletionBy,
            text: message.deletedByOperator
                ? texts.communitiesDeletionKept(sentAt, server)
                : texts.communitiesDeletionGone(sentAt, server),
          ),
          WhyOperator(
            ask: _why,
            at: texts.communitiesDeletionAt,
            unknown: texts.communitiesDeletionUnknown(server),
            below: (told) => _appeal(context, server, told),
          ),
        ],
      );
    },
  );

  Future<ToldByOperator?> _why(UsirApp core) async =>
      switch (await conversation.deletion(messageId: message.messageId)) {
        MessageDeletion(:final atMs, :final reason, :final message) => (
          atMs: atMs,
          reason: reason,
          message: message,
        ),
        null => null,
      };

  static List<Widget> _appeal(
    BuildContext context,
    String server,
    ToldByOperator? told,
  ) {
    final texts = CommunitiesLocalizations.of(context);
    final isOfficial = server == UsirConstants.officialServerName;
    return [
      NoticeCard(
        key: const Key('deletion.appeal'),
        title: texts.communitiesDeletionAppeal,
        text: isOfficial
            ? texts.communitiesDeletionAppealOfficial
            : texts.communitiesDeletionAppealOwn(server),
        actions: [
          if (isOfficial)
            UsirButton(
              key: const Key('deletion.how'),
              label: texts.communitiesDeletionAppealHow,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: () => openWebsite(context, WebsitePage.appeals),
            ),
        ],
      ),
      if (!isOfficial)
        OwnOperatorContact(server: server, saysNeeds: told?.message == null),
    ];
  }
}
