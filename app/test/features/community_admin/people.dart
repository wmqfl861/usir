// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages for managing a community share.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';

import '../communities/communities.dart';

export '../communities/communities.dart';

/// People who want to get into [hiking], or are in it.
const noor = '@unoor:usir.test';
const songci = '@usongci:other.test';

/// An application to join [hiking].
JoinApplication applicationOf(
  String user,
  String? name, {
  String? answer,
  Duration since = const Duration(hours: 1),
}) => JoinApplication(
  userId: user,
  displayName: name,
  answer: answer,
  appliedAtMs: before(since),
);

/// A member of [hiking] who has not been invited into [channels] yet.
WaitingMember waitingFor(
  String user,
  String? name,
  List<String> channels, {
  Duration since = const Duration(hours: 3),
  bool here = false,
  bool changed = false,
}) => WaitingMember(
  userId: user,
  displayName: name,
  sinceMs: before(since),
  channels: channels,
  continuedHere: here,
  identityChanged: changed,
);

/// The community [hiking] with the channels that every community has and one
/// more, for the user as its owner or one of its admins.
CommunityView managed({
  String server = elsewhere,
  CommunityRole role = CommunityRole.admin,
  JoinMode joinMode = JoinMode.approval,
  int applications = 0,
  String? question,
  bool historyVisible = true,
}) {
  final view = communityIn(
    const CommunityState.member(),
    server: server,
    role: role,
    joinMode: joinMode,
    applications: applications,
    channels: [
      channelIn('news', '群公告', kind: ChannelKind.announcement),
      channelIn('general', '综合聊天'),
      channelIn('routes', '路线讨论'),
      channelIn('files', '群文件', kind: ChannelKind.files),
    ],
  );
  return MockCommunity.copyView(
    view,
    settings: MockCommunity.copySettings(
      MockCommunity.defaultSettings,
      historyVisible: historyVisible,
      joinQuestion: () => question,
    ),
  );
}

/// The community's server says no to another member.
final full = MockCommunityErrors.overLimit('members', 5000);

/// Nothing comes from the servers in time.
const slow = UsirError(
  kind: ErrorKind.unavailable,
  code: 'USIR_CLIENT_TIMEOUT',
  message: 'mock error for tests',
);

/// Lets the next [count] invitations of [task] go out.
Future<void> send(WidgetTester tester, MockInviteTask task, int count) async {
  for (var i = 0; i < count; i++) {
    task.sendNext();
    await settle(tester);
  }
}
