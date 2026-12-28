// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';

import '../../generated/usir_constants.g.dart';
import '../generated/api/communities.dart';
import '../generated/api/community.dart';
import '../generated/api/conversation.dart';
import '../generated/api/reports.dart';
import '../mock/mock_communities.dart';
import '../mock/mock_community.dart';
import 'demo_channels.dart';
import 'demo_directory.dart';
import 'demo_people.dart';

/// The communities of the demo data, all of them invented. The account is in
/// the first five, each in another role or state of its channels; for the
/// others it applied, was invited or turned down, or was in them once.
enum DemoCommunity {
  /// The account owns it: end-to-end encrypted, joined with an approval,
  /// with applications, a member who waits for the channels, a muted one and
  /// a banned one.
  hiking('周末爬山'),

  /// The account is an admin: open and not encrypted, on another server,
  /// with 240 members.
  translation('开源翻译 Open Translation', server: 'community.example'),

  /// Joined a moment ago, by invitation: the channels wait for an admin's
  /// phone.
  reading('城南读书会'),

  /// Everyone is muted, the account by name as well, and the community's
  /// server cannot be reached. Its notifications are off, except where
  /// somebody mentions the account.
  games('桌游之夜', server: 'community.example'),

  /// Joined without the earlier messages.
  film('胶片摄影'),
  invited('夜跑小队'),
  applied('旧书交换', server: 'community.example'),
  rejected('观鸟记录'),
  removed('拼车互助'),
  removedByOperator('二手转让'),
  banned('桌面装扮'),
  left('早起打卡'),
  joinUndone('城市骑行', server: 'community.example'),
  dissolved('毕业季');

  const DemoCommunity(
    this.title, {
    this.server = UsirConstants.officialServerName,
  });

  /// The name.
  final String title;

  /// Its server.
  final String server;

  /// The community's ID.
  String get id => 'demo-community-$name';
}

/// The [handle](MemberEntry.handle) of [person] in the member list of every
/// demo community.
String demoHandle(DemoPerson person) => 'demo-member-${person.name}';

/// The communities of the account, and those that the directory
/// ([demoCards]) leads to.
MockCommunitiesApi demoCommunitiesApi() => MockCommunitiesApi(
  userId: DemoPerson.me.id,
  serverName: UsirConstants.officialServerName,
  communities: demoCommunities(),
  previews: {
    for (final card in demoCards())
      card.communityId: CommunityPreview(
        communityId: card.communityId,
        serverName: card.serverName,
        name: card.name,
        avatar: card.avatar,
        memberCount: card.memberCount,
        maxMembers: 5000,
        joinMode: card.joinMode,
        joinQuestion: card.joinMode == JoinMode.approval ? _question : null,
      ),
  },
  clock: _now,
);

/// The communities of [demoCommunitiesApi].
List<MockCommunity> demoCommunities() => _demoCommunities()
  ..forEach(fillDemoChannels)
  ..forEach(_fillReports);

List<MockCommunity> _demoCommunities() => [
  _hiking(),
  _translation(),
  _reading(),
  _games(),
  _film(),
  _outside(
    DemoCommunity.invited,
    const CommunityState.invited(),
    description: '工作日晚上八点，体育场东门集合，配速不限。',
    invitedBy: DemoPerson.xiaotang,
  ),
  _outside(DemoCommunity.applied, const CommunityState.applied()),
  _outside(
    DemoCommunity.rejected,
    const CommunityState.rejected(),
    reason: '目前只接受本市的朋友。',
  ),
  _outside(
    DemoCommunity.removed,
    const CommunityState.removed(byOperator: false),
    reason: '连续三个月没有参加活动。',
    wasIn: true,
  ),
  _outside(
    DemoCommunity.removedByOperator,
    const CommunityState.removed(byOperator: true),
    wasIn: true,
  ),
  _outside(
    DemoCommunity.banned,
    const CommunityState.banned(byOperator: false),
    reason: '多次发布广告。',
    wasIn: true,
  ),
  _outside(DemoCommunity.left, const CommunityState.left(), wasIn: true),
  _outside(
    DemoCommunity.joinUndone,
    const CommunityState.joinUndone(limit: JoinLimit.members, max: 5000),
  ),
  _outside(
    DemoCommunity.dissolved,
    CommunityState.dissolved(atMs: demoTime(const Duration(days: 60))),
    wasIn: true,
  ),
];

/// The reports in [community]: those that the account got as an admin, and
/// those that it sent, one to somebody whom this phone is not sure of and one
/// that nobody confirmed.
void _fillReports(MockCommunity community) {
  final reports = community.reports;
  String at(Duration ago, String Function() report) =>
      withClock(Clock.fixed(clock.now().subtract(ago)), report);
  ReportTarget message(DemoCommunity which, int index) => ReportTarget.message(
    message: ChannelMessage(
      channel: 'general',
      messageId: 'demo-room-${which.name}-general-$index',
    ),
  );
  if (community.id == DemoCommunity.translation.id) {
    reports.setDone(
      at(
        const Duration(days: 3),
        () => reports.receive(
          reporter: 'demo-crowd-12',
          target: message(DemoCommunity.translation, 40),
          reason: ReportReason.other,
          comment: '这条发错频道了。',
        ),
      ),
      done: true,
    );
    at(
      const Duration(hours: 20),
      () => reports.receive(
        reporter: 'demo-crowd-30',
        target: const ReportTarget.message(
          message: ChannelMessage(channel: 'general', messageId: 'demo-gone'),
        ),
        reason: ReportReason.harassment,
        claimedSender: 'demo-crowd-55',
      ),
    );
    at(
      const Duration(hours: 10),
      () => reports.receive(
        reporter: 'demo-crowd-4',
        target: const ReportTarget.member(handle: 'demo-crowd-17'),
        reason: ReportReason.scam,
        comment: '私下找我，说交了钱就能优先通过，让我先转账。',
      ),
    );
  }
  if (community.id == DemoCommunity.reading.id) {
    community.identityProblems[DemoPerson.shuqing.id] =
        MockCommunityErrors.identityChanged;
    at(
      const Duration(hours: 2),
      () => reports
          .send(
            ReportTarget.member(handle: demoHandle(DemoPerson.zhiyuan)),
            ReportReason.impersonation,
            null,
          )
          .reportId,
    );
  }
  if (community.id == DemoCommunity.games.id) {
    reports.giveUp(
      at(
        const Duration(days: 8),
        () => reports
            .send(
              ReportTarget.member(handle: demoHandle(DemoPerson.tomas)),
              ReportReason.spam,
              '每天都在群里发一样的广告。',
            )
            .reportId,
      ),
    );
  }
}

const _question = '你平时多久爬一次山？走过哪些路线？';

int _now() => clock.now().millisecondsSinceEpoch;

MockCommunity _hiking() => _community(
  DemoCommunity.hiking,
  description: '每个周末走一条线，新手友好。集合时间和装备要求看群公告。',
  role: CommunityRole.owner,
  joinMode: JoinMode.approval,
  channels: [
    _channel(DemoCommunity.hiking, 'announcements', '群公告', 0),
    _channel(DemoCommunity.hiking, 'general', '综合聊天', 1, unread: 5),
    _channel(DemoCommunity.hiking, 'routes', '路线讨论', 2),
    _channel(DemoCommunity.hiking, 'rides', '拼车', 3, unread: 1),
    _channel(DemoCommunity.hiking, 'files', '群文件', 4),
  ],
  question: _question,
  listing: const DirectoryListing(
    listed: true,
    category: 'outdoors',
    tags: ['爬山', '新手友好'],
    lang: 'zh-Hans',
  ),
  members: [
    _member(DemoPerson.me, CommunityRole.owner),
    _member(DemoPerson.jiaming, CommunityRole.admin),
    _member(DemoPerson.ada, CommunityRole.admin),
    for (final person in [
      DemoPerson.gu,
      DemoPerson.hemiao,
      DemoPerson.mika,
      DemoPerson.nameless,
      DemoPerson.qiao,
      DemoPerson.shuqing,
      DemoPerson.yuan,
    ])
      _member(
        person,
        CommunityRole.member,
        mutedUntilMs: person == DemoPerson.mika
            ? demoTime(const Duration(hours: -20))
            : null,
      ),
    _member(DemoPerson.xiaotang, CommunityRole.member, invited: true),
  ],
  applications: [
    JoinApplication(
      userId: DemoPerson.songci.id,
      displayName: DemoPerson.songci.nickname,
      answer: '两周一次，走过云台和大圣山的环线。',
      appliedAtMs: demoTime(const Duration(hours: 9)),
    ),
    JoinApplication(
      userId: DemoPerson.noor.id,
      displayName: DemoPerson.noor.nickname,
      appliedAtMs: demoTime(const Duration(minutes: 30)),
    ),
  ],
  waiting: [
    WaitingMember(
      userId: DemoPerson.hemiao.id,
      displayName: DemoPerson.hemiao.nickname,
      sinceMs: demoTime(const Duration(hours: 3)),
      channels: const ['announcements', 'files'],
      continuedHere: false,
      identityChanged: false,
    ),
  ],
  banned: [
    BannedAccount(
      userId: DemoPerson.tomas.id,
      displayName: DemoPerson.tomas.nickname,
      bannedAtMs: demoTime(const Duration(days: 12)),
      reason: '反复发布广告。',
      bannedBy: DemoPerson.jiaming.id,
    ),
  ],
);

MockCommunity _translation() => _community(
  DemoCommunity.translation,
  description:
      'We translate free software into Chinese. 一起把自由软件翻译成中文，任何人都可以加入。',
  role: CommunityRole.admin,
  joinMode: JoinMode.open,
  channels: [
    _channel(DemoCommunity.translation, 'announcements', 'Announcements', 0),
    _channel(DemoCommunity.translation, 'general', 'General', 1, unread: 128),
    _channel(DemoCommunity.translation, 'terms', '术语讨论', 2),
    _channel(DemoCommunity.translation, 'files', 'Files', 3),
  ],
  listing: const DirectoryListing(
    listed: true,
    category: 'technology',
    tags: ['翻译', 'open source'],
    lang: 'zh-Hans',
  ),
  members: [
    _member(DemoPerson.ada, CommunityRole.owner),
    _member(DemoPerson.me, CommunityRole.admin, viewer: CommunityRole.admin),
    for (final (index, name) in _crowd(238).indexed)
      MemberEntry(
        handle: 'demo-crowd-$index',
        userId: _crowdId(index),
        isMe: false,
        invited: false,
        displayName: name,
        role: CommunityRole.member,
        actions: MockCommunity.memberActions(
          CommunityRole.admin,
          CommunityRole.member,
          sameServer: true,
        ),
      ),
  ],
);

MockCommunity _reading() => _community(
  DemoCommunity.reading,
  description: '每月一本，线下讨论。',
  role: CommunityRole.member,
  joinMode: JoinMode.invite,
  channels: [
    _channel(
      DemoCommunity.reading,
      'announcements',
      '群公告',
      0,
      access: const ChannelAccess.waiting(wait: ChannelWait.forAdmin()),
    ),
    _channel(
      DemoCommunity.reading,
      'general',
      '综合聊天',
      1,
      access: ChannelAccess.waiting(
        wait: ChannelWait.chat(
          fallbackAtMs: demoTime(const Duration(hours: -21)),
        ),
      ),
    ),
    _channel(
      DemoCommunity.reading,
      'files',
      '群文件',
      2,
      access: const ChannelAccess.waiting(wait: ChannelWait.forAdmin()),
    ),
  ],
  members: [
    for (final (person, role) in [
      (DemoPerson.shuqing, CommunityRole.owner),
      (DemoPerson.me, CommunityRole.member),
      (DemoPerson.yelan, CommunityRole.member),
      (DemoPerson.zhiyuan, CommunityRole.member),
    ])
      _member(person, role, viewer: CommunityRole.member),
  ],
);

MockCommunity _games() => _community(
  DemoCommunity.games,
  role: CommunityRole.member,
  joinMode: JoinMode.open,
  channels: [
    _channel(DemoCommunity.games, 'announcements', '群公告', 0, unread: 1),
    _channel(DemoCommunity.games, 'general', '综合聊天', 1),
    _channel(DemoCommunity.games, 'files', '群文件', 2),
  ],
  muted: true,
  notifications: const MuteState(muted: true, mentions: true),
  hints: [
    const CommunityHint.serverUnreachable(),
    const CommunityHint.mutedAll(),
    CommunityHint.muted(untilMs: demoTime(const Duration(days: -2))),
  ],
  members: [
    for (final (person, role) in [
      (DemoPerson.mika, CommunityRole.owner),
      (DemoPerson.noor, CommunityRole.admin),
      (DemoPerson.me, CommunityRole.member),
      (DemoPerson.tomas, CommunityRole.member),
    ])
      _member(person, role, viewer: CommunityRole.member),
  ],
);

MockCommunity _film() {
  final joined = demoTime(const Duration(days: 6));
  return _community(
    DemoCommunity.film,
    description: '拍胶片的人，聊相机、冲洗和扫描。',
    role: CommunityRole.member,
    joinMode: JoinMode.approval,
    channels: [
      _channel(DemoCommunity.film, 'announcements', '群公告', 0),
      _channel(
        DemoCommunity.film,
        'general',
        '综合聊天',
        1,
        unread: 32,
        access: ChannelAccess.joined(
          history: HistoryAccess.sinceJoined(
            joinedAtMs: joined,
            reason: SinceJoinedReason.withoutHistoryKeys,
          ),
        ),
      ),
      _channel(
        DemoCommunity.film,
        'sale',
        '器材交流',
        2,
        access: ChannelAccess.joined(
          history: HistoryAccess.sinceJoined(
            joinedAtMs: joined,
            reason: SinceJoinedReason.historyOff,
          ),
        ),
      ),
      _channel(DemoCommunity.film, 'files', '群文件', 3),
    ],
    hints: const [CommunityHint.historyOffForNewMembers()],
    historyVisible: false,
    members: [
      for (final (person, role) in [
        (DemoPerson.yelan, CommunityRole.owner),
        (DemoPerson.gu, CommunityRole.member),
        (DemoPerson.me, CommunityRole.member),
      ])
        _member(person, role, viewer: CommunityRole.member),
    ],
  );
}

/// A community the account is in.
MockCommunity _community(
  DemoCommunity which, {
  String? description,
  required CommunityRole role,
  required JoinMode joinMode,
  required List<ChannelView> channels,
  String? question,
  DirectoryListing? listing,
  bool muted = false,
  MuteState? notifications,
  bool historyVisible = true,
  List<CommunityHint> hints = const [],
  required List<MemberEntry> members,
  List<JoinApplication> applications = const [],
  List<WaitingMember> waiting = const [],
  List<BannedAccount> banned = const [],
}) => MockCommunity(
  CommunityView(
    communityId: which.id,
    serverName: which.server,
    name: which.title,
    description: description,
    state: const CommunityState.member(),
    role: role,
    joinMode: joinMode,
    settings: MockCommunity.copySettings(
      MockCommunity.defaultSettings,
      historyVisible: historyVisible,
      joinQuestion: () => question,
      listing: () => listing,
    ),
    channels: channels,
    unread: channels.fold(0, (sum, channel) => sum + channel.unread),
    actions: MockCommunity.actionsFor(role, joinMode, muted: muted),
    applications: applications.length,
    hints: [
      CommunityHint.encryption(encrypted: joinMode != JoinMode.open),
      CommunityHint.retention(days: MockCommunity.retentionDays.byDefault),
      ...hints,
    ],
    mute: notifications,
  ),
  userId: DemoPerson.me.id,
  members: members..sort(_byRoleAndName),
  applications: applications,
  waiting: waiting,
  banned: banned,
  clock: _now,
);

/// A community the account is not in, or not any more. [wasIn] says that it
/// was, so that the phone knows the channels.
MockCommunity _outside(
  DemoCommunity which,
  CommunityState state, {
  String? description,
  DemoPerson? invitedBy,
  String? reason,
  bool wasIn = false,
}) => MockCommunity(
  CommunityView(
    communityId: which.id,
    serverName: which.server,
    name: which.title,
    description: description,
    state: state,
    invitedBy: invitedBy == null
        ? null
        : CommunityInviter(
            handle: demoHandle(invitedBy),
            displayName: invitedBy.nickname,
          ),
    sinceMs: switch (state) {
      CommunityState_Dissolved(:final atMs) => atMs,
      _ => demoTime(Duration(days: which.index)),
    },
    reason: reason,
    role: CommunityRole.member,
    joinMode: JoinMode.approval,
    channels: [
      if (wasIn)
        for (final (order, (key, name)) in const [
          ('announcements', '群公告'),
          ('general', '综合聊天'),
          ('files', '群文件'),
        ].indexed)
          _channel(
            which,
            key,
            name,
            order,
            access: const ChannelAccess.notJoined(),
          ),
    ],
    unread: 0,
    actions: const [],
    applications: 0,
    hints: const [CommunityHint.encryption(encrypted: true)],
  ),
  userId: DemoPerson.me.id,
  clock: _now,
);

ChannelView _channel(
  DemoCommunity community,
  String key,
  String name,
  int order, {
  int unread = 0,
  ChannelAccess access = const ChannelAccess.joined(
    history: HistoryAccess.full(),
  ),
}) => ChannelView(
  key: key,
  name: name,
  kind: switch (key) {
    'announcements' => ChannelKind.announcement,
    'files' => ChannelKind.files,
    _ => ChannelKind.chat,
  },
  order: order,
  roomId: 'demo-room-${community.name}-$key',
  access: access,
  unread: unread,
);

MemberEntry _member(
  DemoPerson person,
  CommunityRole role, {
  CommunityRole viewer = CommunityRole.owner,
  int? mutedUntilMs,
  bool invited = false,
}) => MemberEntry(
  handle: demoHandle(person),
  userId: person.id,
  isMe: person == DemoPerson.me,
  invited: invited,
  displayName: person.nickname,
  role: role,
  mutedUntilMs: mutedUntilMs,
  actions: person == DemoPerson.me
      ? const []
      : MockCommunity.memberActions(
          viewer,
          role,
          sameServer: person.id.endsWith(
            ':${UsirConstants.officialServerName}',
          ),
          invited: invited,
        ),
);

/// [count] invented names for a long member list, all different; at most 240.
Iterable<String> _crowd(int count) => [
  for (final first in '安白程邓范高韩江康李马倪潘秦任孙唐王夏杨'.split(''))
    for (final last in const [
      '晨',
      '海',
      '静',
      '可',
      '立秋',
      '南',
      '思远',
      '文心',
      '晓光',
      '一帆',
      '雨桐',
      '子墨',
    ])
      '$first$last',
].take(count);

/// The account of the member of [_crowd] at [index].
String _crowdId(int index) {
  final a = 'a'.codeUnitAt(0);
  final letters = String.fromCharCodes([a + index ~/ 26, a + index % 26]);
  return '@ucrowd${letters.padLeft(11, 'a')}:community.example';
}

/// The order of the member list: the owner, the admins, the members, then
/// those who are invited, each by nickname.
int _byRoleAndName(MemberEntry a, MemberEntry b) {
  int rank(MemberEntry entry) =>
      entry.invited ? 3 : CommunityRole.owner.index - entry.role.index;
  final byRank = rank(a).compareTo(rank(b));
  if (byRank != 0) return byRank;
  return (a.displayName ?? '').compareTo(b.displayName ?? '');
}
