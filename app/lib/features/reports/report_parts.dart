// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/core_picture.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/channels_page.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../communities/group_files_view.dart';
import '../communities/member_page.dart';
import '../community_admin/admin_page.dart';
import '../community_admin/person_card.dart';
import 'l10n/reports_localizations.dart';
import 'report_texts.dart';

/// The reasons for a report: a tap on one goes on with it.
class ReasonsSection extends StatelessWidget {
  const ReasonsSection({super.key, required this.onChosen, this.footer});

  /// Takes the reason.
  final ValueChanged<ReportReason> onChosen;

  /// An explanation below.
  final String? footer;

  @override
  Widget build(BuildContext context) => Section(
    footer: footer,
    children: [
      for (final reason in ReportReason.values)
        SectionRow(
          key: Key('report.reason.${reason.name}'),
          title: reason.label(context),
          onTap: () => onChosen(reason),
        ),
    ],
  );
}

/// The field for what the user wants to add to a report. It says so when
/// that is too long.
class ReportCommentField extends StatelessWidget {
  const ReportCommentField({
    super.key,
    required this.comment,
    required this.send,
    this.advice,
  });

  /// What they wrote. Whoever builds this builds it again when that changes.
  final TextEditingController comment;

  /// Sends the report. Its error goes away when the user writes on.
  final UserAction send;

  /// What to keep in mind while writing.
  final String? advice;

  @override
  Widget build(BuildContext context) => LabeledField(
    label: ReportsLocalizations.of(context).reportsComment,
    field: (label) => TextField(
      key: const Key('report.comment'),
      controller: comment,
      enabled: !send.running,
      minLines: 3,
      maxLines: 8,
      textCapitalization: TextCapitalization.sentences,
      decoration: InputDecoration(
        label: label,
        alignLabelWithHint: true,
        helperText: advice,
        helperMaxLines: 10,
        errorText: tooLongText(context, comment.text, maxReportComment),
      ),
      onChanged: (_) => send.clear(),
    ),
  );
}

/// The picture of somebody in a report, in the same colour as beside their
/// messages.
class ReportPersonAvatar extends StatelessWidget {
  const ReportPersonAvatar({
    super.key,
    required this.person,
    required this.size,
  });

  /// Who it is.
  final ReportPerson person;

  /// Its width and height.
  final double size;

  @override
  Widget build(BuildContext context) => Avatar(
    id: person.handle,
    name: person.displayName,
    image: CorePicture.maybe(context, person.avatar, width: size),
    size: size,
  );
}

/// The picture in front of a report in a list: that of the member, or a sign
/// when nobody knows who it is about.
class ReportedPicture extends StatelessWidget {
  const ReportedPicture({super.key, required this.reported});

  /// Who is reported, if anybody vouches for that.
  final ReportPerson? reported;

  @override
  Widget build(BuildContext context) => switch (reported) {
    null => const RowIcon(icon: Icons.person_off_outlined, tone: Tone.warning),
    final reported => ReportPersonAvatar(
      person: reported,
      size: ListRow.leadingSize,
    ),
  };
}

/// Somebody in a report: the nickname, for the owner and admins the account,
/// and what they are in the community. A tap opens the page about them.
class ReportPersonRow extends StatelessWidget {
  const ReportPersonRow({
    super.key,
    required this.community,
    required this.person,
    this.subtitle,
  });

  /// The community.
  final CommunityView community;

  /// Who it is.
  final ReportPerson person;

  /// What there is to know about them here, in place of the account.
  final String? subtitle;

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => _row(context, readOnly: readOnly),
  );

  Widget _row(BuildContext context, {required bool readOnly}) => SectionRow(
    key: Key('report.person.${person.handle}'),
    leading: ReportPersonAvatar(person: person, size: 40),
    title: memberName(context, person.displayName),
    subtitle: subtitle ?? person.userId,
    trailing: switch (person.role) {
      // Without a login the phone does not know either who is still there.
      null when readOnly => null,
      null => Tag(label: ReportsLocalizations.of(context).reportsLeft),
      CommunityRole.member => null,
      final role => Tag(label: roleText(context, role), tone: Tone.info),
    },
    onTap: community.state is CommunityState_Member
        ? () => openPage<void>(
            context,
            MemberPage(
              communityId: community.communityId,
              memberId: person.handle,
              name: person.displayName,
            ),
          )
        : null,
  );
}

/// Whom and what a report is about: the member, and the message with the way
/// to where it is.
class ReportedSection extends StatelessWidget {
  const ReportedSection({
    super.key,
    required this.community,
    required this.reported,
    required this.message,
    this.footer,
  });

  /// The community.
  final CommunityView community;

  /// Who is reported, if anybody vouches for that.
  final ReportPerson? reported;

  /// The message, where it is about one and this phone can show it.
  final ChannelMessage? message;

  /// An explanation below.
  final String? footer;

  @override
  Widget build(BuildContext context) => Section(
    title: ReportsLocalizations.of(context).reportsReported,
    footer: footer,
    children: [
      if (reported case final reported?)
        ReportPersonRow(community: community, person: reported),
      if (message case final message?) _way(context, message),
    ],
  );

  Widget _way(BuildContext context, ChannelMessage message) {
    final texts = ReportsLocalizations.of(context);
    final channel = community.channels
        .where((channel) => channel.key == message.channel)
        .firstOrNull;
    if (channel == null) {
      return SectionRow(title: texts.reportsChannelGone);
    }
    if (channel.kind == ChannelKind.files) {
      return SectionRow(
        key: const Key('report.file'),
        title: texts.reportsSeeFile,
        onTap: () => openPage<void>(
          context,
          ReportedFilePage(
            communityId: community.communityId,
            messageId: message.messageId,
          ),
        ),
      );
    }
    return SectionRow(
      key: const Key('report.message'),
      title: texts.reportsSeeMessage,
      subtitle: texts.reportsInChannel(channelName(context, channel.name)),
      onTap: () => openPage<void>(
        context,
        ChannelsPage(
          communityId: community.communityId,
          channel: channel.key,
          message: message.messageId,
        ),
      ),
    );
  }
}

/// A group file that was reported, with everything that the user can do with
/// it.
class ReportedFilePage extends StatelessWidget {
  const ReportedFilePage({
    super.key,
    required this.communityId,
    required this.messageId,
  });

  /// The community.
  final String communityId;

  /// The message that brought the file.
  final String messageId;

  @override
  Widget build(BuildContext context) => PageOfCommunity(
    communityId: communityId,
    builder: (context, community) {
      final texts = ReportsLocalizations.of(context);
      final gone = PagePlaceholder(
        icon: Icons.folder_off_outlined,
        title: texts.reportsFileGone,
        text: texts.reportsFileGoneText,
      );
      final channel = community.channels
          .where((channel) => channel.kind == ChannelKind.files)
          .firstOrNull;
      return AdminPage.custom(
        community: community,
        title: texts.reportsReportedFile,
        whileClosing: true,
        body: channel?.roomId == null
            ? gone
            : GroupFilesView.only(
                community: community,
                channel: channel!,
                only: (file) => file.messageId == messageId,
                none: gone,
              ),
      );
    },
  );
}

/// Why somebody or something was reported, what the reporter added, and when
/// that was.
class ReportSection extends StatelessWidget {
  const ReportSection({
    super.key,
    required this.reason,
    required this.comment,
    required this.sentAtMs,
  });

  /// Why.
  final ReportReason reason;

  /// What the reporter added, if anything.
  final String? comment;

  /// When, milliseconds since the Unix epoch.
  final int sentAtMs;

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return Section(
      children: [
        SectionRow(title: texts.reportsReason, value: reason.label(context)),
        if (comment?.trim() case final comment? when comment.isNotEmpty)
          PersonFact(title: texts.reportsWhat, child: Text(comment)),
        SectionRow(
          title: texts.reportsWhen,
          value: fullTime(
            context,
            DateTime.fromMillisecondsSinceEpoch(sentAtMs),
          ),
        ),
      ],
    );
  }
}

/// The operators who got a report, each with the name of their server.
class OperatorsSection extends StatelessWidget {
  const OperatorsSection({
    super.key,
    required this.page,
    required this.recipients,
    this.footer,
  });

  /// The page that this is on, for the keys of the rows.
  final String page;

  /// Who got it.
  final List<OperatorRecipient> recipients;

  /// An explanation below.
  final String? footer;

  @override
  Widget build(BuildContext context) => Section(
    title: ReportsLocalizations.of(context).reportsWentTo,
    footer: footer,
    children: [
      for (final OperatorRecipient(:kind, :serverName) in recipients)
        SectionRow(
          key: Key('$page.to.${kind.name}'),
          title: kind.label(context),
          // Nobody has to name the server of the directory.
          subtitle: serverName.isEmpty ? null : serverName,
        ),
    ],
  );
}

/// In place of a report that is off the list.
class ReportGone extends StatelessWidget {
  const ReportGone({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return PagePlaceholder(
      icon: Icons.flag_outlined,
      title: texts.reportsGone,
      text: texts.reportsGoneText,
    );
  }
}
