// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages for communities share.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_reports.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

import '../../support/page_goldens.dart';

export '../../support/opened_page.dart';
export '../../support/page_goldens.dart';
export '../../support/taps.dart';

/// The account in these tests.
const me = '@ume:usir.test';

/// The community in most of these tests, and its server.
const hiking = 'community-hiking';
const elsewhere = 'other.test';

/// The server of [me], and how its operator says to reach them, for a test
/// that gives it to the server.
const here = 'usir.test';
const hereContact = OperatorContact(email: 'help@usir.test');

/// An error of the network.
const offline = UsirError(
  kind: ErrorKind.network,
  code: 'USIR_CLIENT_NETWORK',
  message: 'mock error for tests',
);

/// A time [ago] before the pictures, as the core library gives it.
int before(Duration ago) => pictureTime.subtract(ago).millisecondsSinceEpoch;

/// When a community is dissolved that the operator of its server is closing:
/// 2026-07-08 14:30, a week after the pictures.
final dissolution = before(-const Duration(days: 7));

/// The community [hiking], with the user in [state].
CommunityView communityIn(
  CommunityState state, {
  String id = hiking,
  String server = elsewhere,
  String name = '周末爬山',
  String? description,
  Duration? since,
  String? reason,
  CommunityRole role = CommunityRole.member,
  String? nickname,
  JoinMode? joinMode = JoinMode.approval,
  bool wasIn = false,
  ChannelAccess? access,
  int unread = 0,
  int applications = 0,
  List<CommunityHint> hints = const [],
  List<ChannelView>? channels,
}) {
  final member = state is CommunityState_Member;
  return CommunityView(
    communityId: id,
    serverName: server,
    name: name,
    description: description,
    state: state,
    sinceMs: since == null ? null : before(since),
    reason: reason,
    role: role,
    nickname: nickname,
    joinMode: joinMode,
    settings: member ? MockCommunity.defaultSettings : null,
    channels:
        channels ??
        [
          if (member || wasIn)
            channelIn(
              'general',
              '综合聊天',
              access:
                  access ??
                  (member
                      ? const ChannelAccess.joined(
                          history: HistoryAccess.full(),
                        )
                      : const ChannelAccess.notJoined()),
              unread: unread,
            ),
        ],
    unread: unread,
    actions: member && joinMode != null
        ? MockCommunity.actionsFor(role, joinMode)
        : const [],
    applications: applications,
    hints: [
      if (joinMode != null)
        CommunityHint.encryption(encrypted: joinMode != JoinMode.open),
      if (member) const CommunityHint.retention(days: 90),
      ...hints,
    ],
  );
}

/// A channel, with the user in it.
ChannelView channelIn(
  String key,
  String name, {
  ChannelKind kind = ChannelKind.chat,
  bool created = true,
  ChannelAccess access = const ChannelAccess.joined(
    history: HistoryAccess.full(),
  ),
  int unread = 0,
}) => ChannelView(
  key: key,
  name: name,
  kind: kind,
  order: 0,
  roomId: created ? 'room-$key' : null,
  access: access,
  unread: unread,
);

/// A member of [hiking], as somebody with the role [viewer] sees them. The
/// account is on the same server as the community, or [far] from it.
MemberEntry memberIn(
  String handle,
  String? name, {
  bool far = false,
  CommunityRole role = CommunityRole.member,
  CommunityRole viewer = CommunityRole.member,
  bool invited = false,
  Duration? muted,
  String? picture,
}) {
  final own = handle == 'me';
  return MemberEntry(
    handle: handle,
    userId: own ? me : '@u$handle:${far ? elsewhere : 'usir.test'}',
    isMe: own,
    invited: invited,
    displayName: name,
    avatar: picture,
    role: role,
    mutedUntilMs: muted == null ? null : before(-muted),
    actions: own
        ? const []
        : MockCommunity.memberActions(
            viewer,
            role,
            sameServer: !far,
            invited: invited,
          ),
  );
}

/// What the server says of [hiking] to those who are not in it.
CommunityPreview previewOf({
  String id = hiking,
  String name = '周末爬山',
  int members = 128,
  int? max = 5000,
  JoinMode joinMode = JoinMode.approval,
  String? question,
  int? dissolvesAtMs,
}) => CommunityPreview(
  communityId: id,
  serverName: elsewhere,
  name: name,
  memberCount: members,
  maxMembers: max,
  joinMode: joinMode,
  joinQuestion: question,
  dissolvesAtMs: dissolvesAtMs,
);

/// A community that remembers what the app changed in it, and what it told
/// those it turned down or removed.
class TestCommunity extends MockCommunity {
  TestCommunity(
    super.view, {
    super.userId,
    super.members,
    super.applications,
    super.waiting,
    super.banned,
    super.clock,
  });

  /// The changes that the app asked for, whatever became of them.
  final List<CommunityChange> changes = [];

  /// What a new picture waits for, if anything, as on a slow network.
  Completer<void>? upload;

  /// What the answer to a change waits for, if anything. The change shows
  /// before that, as it may with the real core library.
  Completer<void>? answer;

  @override
  Future<ChangeEffect> change({required CommunityChange change}) async {
    changes.add(change);
    if (change is CommunityChange_Picture) await upload?.future;
    final effect = await super.change(change: change);
    await answer?.future;
    return effect;
  }

  @override
  Future<void> setAvatar({String? path}) async {
    await upload?.future;
    return super.setAvatar(path: path);
  }

  @override
  Future<void> setNickname({String? nickname}) async {
    await answer?.future;
    return super.setNickname(nickname: nickname);
  }

  @override
  Future<SentReport> report({
    required ReportTarget target,
    required ReportReason reason,
    String? comment,
  }) async {
    await answer?.future;
    return super.report(target: target, reason: reason, comment: comment);
  }

  /// How often the app asked what the directory makes of the listing.
  int listingAsked = 0;

  /// What the answer to that waits for, if anything, as on a slow network.
  /// It is the one from when the app asked.
  Completer<void>? listingWaits;

  @override
  Future<ListingStatus> listingStatus() async {
    listingAsked++;
    final wait = listingWaits;
    final status = await super.listingStatus();
    await wait?.future;
    return status;
  }

  /// How often the app asked why the operator closes the community.
  int closingAsked = 0;

  /// What the answer to that waits for, if anything, as on a slow network.
  Completer<void>? closingWaits;

  @override
  Future<CommunityClosing?> closing() async {
    closingAsked++;
    await closingWaits?.future;
    return super.closing();
  }

  /// The accounts whose applications were rejected, and for what reasons.
  final List<(String, String?)> rejected = [];

  @override
  Future<void> rejectApplication({
    required String userId,
    String? reason,
  }) async {
    await super.rejectApplication(userId: userId, reason: reason);
    rejected.add((userId, reason));
  }

  /// The accounts that were removed, and for what reasons.
  final List<(String, String?)> removed = [];

  @override
  Future<void> removeMember({required String userId, String? reason}) async {
    await super.removeMember(userId: userId, reason: reason);
    removed.add((userId, reason));
  }

  /// The owner makes the user an ordinary member again.
  void demoted() {
    final mode = current.joinMode ?? JoinMode.open;
    current = MockCommunity.copyView(
      current,
      role: CommunityRole.member,
      actions: MockCommunity.actionsFor(CommunityRole.member, mode),
      applications: 0,
    );
  }
}

/// Communities as the account [me] has them, which count how often the app
/// asks for a preview.
class TestCommunities extends MockCommunitiesApi {
  TestCommunities({
    List<CommunityView> views = const [],
    List<MemberEntry> members = const [],
    List<JoinApplication> applications = const [],
    List<WaitingMember> waiting = const [],
    List<BannedAccount> banned = const [],
    CommunityPreview? preview,
    UsirError? error,
  }) : super(
         userId: me,
         serverName: 'usir.test',
         communities: [
           for (final view in views)
             TestCommunity(
               view,
               userId: me,
               members: members,
               applications: applications,
               waiting: waiting,
               banned: banned,
               clock: () => before(Duration.zero),
             ),
         ],
         previews: {?preview?.communityId: ?preview},
         previewErrors: {hiking: ?error},
         clock: () => before(Duration.zero),
       );

  /// [hiking] itself, for what others do there.
  TestCommunity get inside => community(hiking)! as TestCommunity;

  /// How often the app asked what a community is like.
  int previewsAsked = 0;

  /// What leaving fails with, if anything.
  UsirError? leaveError;

  /// What deleting a community from the phone fails with, if anything.
  UsirError? deleteError;

  /// What opening a community fails with, if anything, and so every change
  /// in it.
  UsirError? openError;

  /// What getting into a community and out of it waits for, if anything, as
  /// with a server that takes its time. Nothing has changed before.
  Completer<void>? answer;

  /// What creating a community fails with, if anything.
  UsirError? createError;

  /// The communities that the app asked for.
  final List<NewCommunity> asked = [];

  @override
  Future<String> createCommunity({required NewCommunity community}) async {
    asked.add(community);
    await answer?.future;
    if (createError case final error?) throw error;
    return super.createCommunity(community: community);
  }

  @override
  Future<void> joinCommunity({required String communityId}) async {
    await answer?.future;
    return super.joinCommunity(communityId: communityId);
  }

  @override
  Future<void> applyToCommunity({
    required String communityId,
    String? answer,
  }) async {
    await this.answer?.future;
    return super.applyToCommunity(communityId: communityId, answer: answer);
  }

  @override
  Future<CommunityPreview> previewCommunity({required String communityId}) {
    previewsAsked++;
    return super.previewCommunity(communityId: communityId);
  }

  @override
  Future<void> leaveCommunity({required String communityId}) async {
    await answer?.future;
    if (leaveError case final error?) throw error;
    return super.leaveCommunity(communityId: communityId);
  }

  @override
  Future<void> forgetCommunity({required String communityId}) async {
    await answer?.future;
    if (deleteError case final error?) throw error;
    return super.forgetCommunity(communityId: communityId);
  }

  @override
  Future<Community> openCommunity({required String communityId}) async {
    if (openError case final error?) throw error;
    return super.openCommunity(communityId: communityId);
  }

  /// Where the account is with [hiking] now; null once it is off the list.
  CommunityState? get state => community(hiking)?.current.state;
}

/// Communities that never answer, as while the core library starts.
class SilentCommunities extends MockCommunitiesApi {
  @override
  Stream<List<CommunityListDiff>> communityList() =>
      Stream<List<CommunityListDiff>>.multi((_) {});
}

/// A mock core with the account [me] signed in on [server], which has the
/// name `usir.test`. The account has the name [ownName].
MockUsirApp signedIn(
  MockCommunitiesApi communities, {
  SessionPhase phase = SessionPhase.signedIn,
  MockServer? server,
  MockChatsApi? chats,
  MockDirectoryApi? directory,
  MockReportsApi? reports,
  Map<String, LinkTarget>? links,
  MockSecurityApi? security,
  String? ownName = '小雨',
}) => MockUsirApp(
  phone: MockPhone(
    session: SessionState(phase: phase, userId: me),
    profile: OwnProfile(userId: me, name: ownName),
    servers: [server ?? MockServer(name: 'usir.test')],
  ),
  communities: communities,
  chats: chats,
  directory: directory,
  reports: reports,
  links: links,
  security: security,
);

/// The smallest phone lies on its side, with the largest letters and the
/// keyboard open: a page has hardly any room below its title.
Future<void> layOnItsSide(WidgetTester tester) async {
  tester.view
    ..devicePixelRatio = 1
    ..physicalSize = smallPhone.flipped
    ..viewInsets = const FakeViewPadding(bottom: 160);
  tester.platformDispatcher.textScaleFactorTestValue = largeText;
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  await settle(tester);
}
