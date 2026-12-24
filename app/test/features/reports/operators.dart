// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the reports to the operators of servers share.

import 'dart:async';

import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_reports.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

import '../community_admin/people.dart';
import '../conversation/conversations.dart' as talk;
import '../messages/pages.dart' as chats;

/// The account of Ben, who writes to the user, on the server [elsewhere].
const benHere = chats.ben;

/// A private chat with Ben.
ChatSummary chatWithBen({
  ChatState state = ChatState.active,
  ChatRequest? request,
  bool blocked = false,
}) => chats.chatWith(
  name: 'Ben',
  user: benHere,
  state: state,
  request: request,
  blocked: blocked,
);

/// What Ben wrote and what the user answered.
MockConversation fromBen() => MockConversation(
  'chat',
  items: [
    talk.item(
      talk.incoming(
        'first',
        '在吗？上次活动我见过你。',
        ago: const Duration(minutes: 50),
        path: MessagePath.server,
      ),
    ),
    talk.item(
      talk.outgoing(
        'answer',
        '不认识你，请不要再找我。',
        ago: const Duration(minutes: 40),
        sending: const SendState.delivered(),
        path: MessagePath.server,
      ),
    ),
    talk.item(
      talk.incoming(
        'threat',
        '我知道你住在哪里，你最好回我。',
        ago: const Duration(minutes: 30),
        path: MessagePath.server,
      ),
    ),
    talk.item(
      talk.incoming(
        'again',
        '不回我，我就到你公司门口等你。',
        ago: const Duration(minutes: 5),
        path: MessagePath.direct,
      ),
    ),
  ],
);

/// A mock core with a private chat with Ben.
MockUsirApp withBen({
  ChatState state = ChatState.active,
  ChatRequest? request,
  bool blocked = false,
  MockReportsApi? operators,
}) => chats.signedIn(
  MockChatsApi(
    userId: me,
    chats: [chatWithBen(state: state, request: request, blocked: blocked)],
  )..conversations['chat'] = fromBen(),
  reports: operators,
);

/// Operators whose servers take their time to answer.
class SlowReports extends MockReportsApi {
  /// What the next question waits for; `null` for nothing.
  Completer<void>? asking;

  /// What the next report waits for.
  Completer<void>? sending;

  /// The questions so far: whether the report was to be passed on.
  final List<bool> asked = [];

  @override
  Future<List<OperatorRecipient>> recipients({
    required OperatorReportTarget target,
    required bool forward,
  }) async {
    asked.add(forward);
    await asking?.future;
    return super.recipients(target: target, forward: forward);
  }

  @override
  Future<OperatorReceipt> submit({required OperatorReport report}) async {
    await sending?.future;
    return super.submit(report: report);
  }
}

/// The directory, which lists [hiking].
MockDirectoryApi listing() => MockDirectoryApi(
  cards: const [
    DirectoryCard(
      communityId: hiking,
      serverName: elsewhere,
      name: '周末爬山',
      category: 'outdoors',
      tags: ['徒步'],
      lang: 'zh',
      joinMode: JoinMode.approval,
      memberCount: 128,
      updatedAtMs: 0,
    ),
  ],
);
