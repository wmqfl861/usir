// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the report pages share.

import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_reports.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/reports/report_page.dart';

import '../communities/group_files.dart';
import '../community_admin/people.dart';
import '../conversation/conversations.dart' as talk;

export '../communities/group_files.dart' hide ada, ben, cleo;
export '../community_admin/people.dart';

/// What 小本 wrote in 综合聊天 and uploaded to 群文件, and a message there that
/// nobody vouches for.
const said = ChannelMessage(channel: 'general', messageId: 'said');
const uploaded = ChannelMessage(channel: 'files', messageId: 'uploaded');
const unvouched = ChannelMessage(channel: 'general', messageId: 'unvouched');

/// 小本, as somebody whom the user reports.
const ben = ReportedMember(handle: 'ben', name: '小本');

/// Who is in [hiking] for a user with [role]: Ada and Cleo, who run it, 小本
/// and the user.
List<MemberEntry> people(CommunityRole role) => [
  memberIn(
    'ada',
    'Ada',
    role: role == CommunityRole.owner
        ? CommunityRole.admin
        : CommunityRole.owner,
    viewer: role,
  ),
  memberIn('cleo', 'Cleo', role: CommunityRole.admin, viewer: role),
  memberIn('ben', '小本', viewer: role),
  memberIn('me', '小满', role: role, viewer: role),
];

/// [hiking] on the mock core, where the user has a role and reports are sent.
class Reporting {
  /// The user has [role] there, among [members] or [people]. The community
  /// is on [server]; [directory] and [operators] take part in what is
  /// reported to the operators of servers.
  Reporting({
    CommunityRole role = CommunityRole.member,
    List<MemberEntry>? members,
    JoinMode joinMode = JoinMode.approval,
    SessionPhase phase = SessionPhase.signedIn,
    String server = elsewhere,
    MockDirectoryApi? directory,
    MockReportsApi? operators,
  }) {
    communities = TestCommunities(
      views: [managed(server: server, role: role, joinMode: joinMode)],
      members: members ?? people(role),
    );
    community.channels['general'] = general;
    community.channels['files'] = files;
    core = signedIn(
      communities,
      phase: phase,
      directory: directory,
      reports: operators,
    );
  }

  /// The core library.
  late final MockUsirApp core;

  /// The user's communities.
  late final TestCommunities communities;

  /// What is in 综合聊天.
  final general = MockConversation(
    'room-general',
    items: [
      talk.item(
        talk.incoming('asked', '明天几点集合？', ago: const Duration(minutes: 30)),
      ),
      talk.item(
        talk.incoming(
          said.messageId,
          '低价出全套登山装备，先付款再发货，加我私聊。',
          ago: const Duration(minutes: 20),
          sender: talk.ben,
        ),
      ),
      talk.item(
        talk.incoming(
          unvouched.messageId,
          '',
          sender: null,
          content: const MessageContent.unvouched(
            reason: UnvouchedReason.unknownDevice,
          ),
        ),
      ),
    ],
  );

  /// What is in 群文件.
  final files = FilesChannel(
    items: [talk.item(fileOf(uploaded.messageId, '内部名单.xlsx'))],
  );

  /// [hiking] itself.
  TestCommunity get community => communities.inside;

  /// The reports there.
  MockCommunityReports get reports => community.reports;

  /// The page on which the user reports [subject].
  ReportPage page(ReportSubject subject) =>
      ReportPage(community: community.current, subject: subject);

  /// [message] as what the user reports.
  ReportedMessage about(ChannelMessage message) => ReportedMessage(
    channel: community.current.channels.firstWhere(
      (channel) => channel.key == message.channel,
    ),
    message: community.messageIn(message)!,
  );

  /// The user has sent a report about [target], 小本 unless it says something
  /// else. Gives its ID.
  String sent({
    ReportTarget target = const ReportTarget.member(handle: 'ben'),
    ReportReason reason = ReportReason.spam,
    String? comment,
  }) => reports.send(target, reason, comment).reportId;
}
