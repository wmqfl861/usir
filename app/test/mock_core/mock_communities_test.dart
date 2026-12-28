// SPDX-License-Identifier: AGPL-3.0-only

// The mock of CommunitiesApi behaves as core/usir-ffi/src/api/communities.rs
// documents: the list starts with the whole list, members' communities
// first; creating, previewing, joining, applying and leaving, with the
// server's codes and repeated calls that do nothing; a join that the server
// undid; invitations, which leave nothing behind of a community that the
// account was never in; and deleting one from the phone that the account is
// out of.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

final _isDissolved = _throwsUsir(
  'USIR_COMMUNITY_DISSOLVED',
  ErrorKind.notFound,
);

CommunityView _view(
  String id,
  String name,
  CommunityState state, {
  CommunityRole role = CommunityRole.member,
  JoinMode mode = JoinMode.open,
}) => CommunityView(
  communityId: id,
  serverName: 'usir.test',
  name: name,
  state: state,
  role: role,
  joinMode: mode,
  channels: [
    ChannelView(
      key: 'general',
      name: '综合聊天',
      kind: ChannelKind.chat,
      order: 0,
      roomId: '!general-$id',
      access: state is CommunityState_Member
          ? const ChannelAccess.joined(history: HistoryAccess.full())
          : const ChannelAccess.notJoined(),
      unread: 0,
    ),
  ],
  unread: 0,
  actions: state is CommunityState_Member
      ? MockCommunity.actionsFor(role, mode)
      : const [],
  applications: 0,
  hints: const [],
);

/// The picture of the communities of [_preview].
const _picture = 'mxc://hs2.usir.test/picture';

CommunityPreview _preview(
  String id,
  String name,
  JoinMode mode, {
  int? dissolvesAtMs,
}) => CommunityPreview(
  communityId: id,
  serverName: 'hs2.usir.test',
  name: name,
  avatar: _picture,
  memberCount: 42,
  maxMembers: 5000,
  joinMode: mode,
  joinQuestion: mode == JoinMode.approval ? '为什么想加入？' : null,
  dissolvesAtMs: dissolvesAtMs,
);

/// Applies [batch] to [list] as the app does.
void _apply(List<CommunityView> list, List<CommunityListDiff> batch) {
  for (final diff in batch) {
    switch (diff) {
      case CommunityListDiff_Reset(:final items):
        list
          ..clear()
          ..addAll(items);
      case CommunityListDiff_Insert(:final index, :final item):
        list.insert(index, item);
      case CommunityListDiff_Update(:final index, :final item):
        list[index] = item;
      case CommunityListDiff_Remove(:final index):
        list.removeAt(index);
    }
  }
}

List<String> _ids(List<CommunityView> list) => [
  for (final v in list) v.communityId,
];

void main() {
  setUpAll(installThrowingCore);

  test('the list starts with the whole list, members first, by name', () async {
    final api = MockCommunitiesApi(
      communities: [
        MockCommunity(_view('c', 'C 摄影', const CommunityState.member())),
        MockCommunity(_view('a', 'A 登山', const CommunityState.applied())),
        MockCommunity(_view('b', 'B 读书', const CommunityState.member())),
      ],
    );
    final batches = <List<CommunityListDiff>>[];
    final subscription = api.communityList().listen(batches.add);
    await pumpEventQueue();
    final reset = batches.single.single as CommunityListDiff_Reset;
    expect(_ids(reset.items), ['b', 'c', 'a']);
    await subscription.cancel();
  });

  test('the list has a change before the call returns that made it', () async {
    final api = MockCommunitiesApi(
      previews: {
        'open': _preview('open', '摄影', JoinMode.open),
        'approval': _preview('approval', '登山', JoinMode.approval),
      },
    );
    final list = <CommunityView>[];
    final subscription = api.communityList().listen((b) => _apply(list, b));
    await pumpEventQueue();
    CommunityState? stateOf(String id) =>
        list.where((v) => v.communityId == id).firstOrNull?.state;

    final created = await api.createCommunity(
      community: const NewCommunity(name: '读书会', joinMode: JoinMode.open),
    );
    expect(stateOf(created), const CommunityState.member());
    await api.joinCommunity(communityId: 'open');
    expect(stateOf('open'), const CommunityState.member());
    await api.applyToCommunity(communityId: 'approval');
    expect(stateOf('approval'), const CommunityState.applied());
    await api.leaveCommunity(communityId: 'open');
    expect(stateOf('open'), const CommunityState.left());
    await subscription.cancel();
  });

  test('creating a community, within the limits', () async {
    final api = MockCommunitiesApi(ownedLimit: 1);
    final batches = <List<CommunityListDiff>>[];
    final subscription = api.communityList().listen(batches.add);

    for (final name in ['', '名' * 65]) {
      await expectLater(
        api.createCommunity(
          community: NewCommunity(name: name, joinMode: JoinMode.open),
        ),
        _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
      );
    }
    await expectLater(
      api.createCommunity(
        community: NewCommunity(
          name: '读书会',
          description: '字' * 1001,
          joinMode: JoinMode.open,
        ),
      ),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    expect(api.communities, isEmpty);

    final id = await api.createCommunity(
      community: NewCommunity(
        name: '名' * 64,
        description: '每周读一本书',
        joinMode: JoinMode.approval,
        retentionDays: 30,
      ),
    );
    await pumpEventQueue();
    final view = (batches.last.single as CommunityListDiff_Insert).item;
    expect(view.communityId, id);
    expect(view.role, CommunityRole.owner);
    expect(view.settings!.retentionDays, 30);
    expect(view.state, const CommunityState.member());
    expect(view.joinMode, JoinMode.approval);
    expect(view.description, '每周读一本书');
    expect(view.channels.map((c) => c.key), [
      'general',
      'announcements',
      'files',
    ]);
    expect(view.actions, contains(CommunityAction.dissolve));
    expect(view.actions, isNot(contains(CommunityAction.leave)));
    expect(view.hints, [
      const CommunityHint.encryption(encrypted: true),
      const CommunityHint.retention(days: 30),
    ]);

    // The account owns as many as the server allows.
    await expectLater(
      api.createCommunity(
        community: const NewCommunity(name: '第二个', joinMode: JoinMode.open),
      ),
      throwsA(MockCommunityErrors.overLimit('owned_communities', 1)),
    );

    final community = await api.openCommunity(communityId: id);
    expect(await api.openCommunity(communityId: id), same(community));
    // One who is only invited does not count as a member.
    (community as MockCommunity).memberInvited('@bob:usir.test');
    final preview = await api.previewCommunity(communityId: id);
    expect(preview.name, '名' * 64);
    expect(preview.memberCount, 1);
    expect(preview.maxMembers, api.maxMembers);
    await subscription.cancel();
  });

  test("the retention must be within the server's range", () async {
    final api = MockCommunitiesApi();
    for (final days in [6, 366]) {
      await expectLater(
        api.createCommunity(
          community: NewCommunity(
            name: '读书会',
            joinMode: JoinMode.approval,
            retentionDays: days,
          ),
        ),
        throwsA(MockCommunityErrors.overLimit('retention_days', 365)),
      );
    }
    expect(api.communities, isEmpty);
    for (final days in [7, 365]) {
      final id = await api.createCommunity(
        community: NewCommunity(
          name: '保留$days天',
          joinMode: JoinMode.approval,
          retentionDays: days,
        ),
      );
      expect(
        api.communities.firstWhere((v) => v.communityId == id).hints,
        contains(CommunityHint.retention(days: days)),
      );
    }
  });

  test('dissolved communities do not count as owned', () async {
    final api = MockCommunitiesApi(
      ownedLimit: 1,
      communities: [
        MockCommunity(
          _view(
            'old',
            '旧社群',
            const CommunityState.dissolved(atMs: 1000),
            role: CommunityRole.owner,
          ),
        ),
      ],
    );
    final id = await api.createCommunity(
      community: const NewCommunity(name: '新社群', joinMode: JoinMode.open),
    );
    expect(api.communities.map((v) => v.communityId), [id, 'old']);
    await expectLater(
      api.createCommunity(
        community: const NewCommunity(name: '第三个', joinMode: JoinMode.open),
      ),
      throwsA(MockCommunityErrors.overLimit('owned_communities', 1)),
    );
  });

  test('previews come from the server, errors too', () async {
    final api = MockCommunitiesApi(
      previews: {'hike': _preview('hike', '登山', JoinMode.approval)},
      previewErrors: {
        'far': MockCommunityErrors.remoteUnreachable,
        'gone': MockCommunityErrors.dissolved,
      },
    );
    final preview = await api.previewCommunity(communityId: 'hike');
    expect(preview.joinQuestion, '为什么想加入？');
    expect(preview.memberCount, 42);
    await expectLater(
      api.previewCommunity(communityId: 'far'),
      _throwsUsir('USIR_COMMUNITY_REMOTE_UNREACHABLE', ErrorKind.unavailable),
    );
    // The code only: its kind is open (communities.rs).
    await expectLater(api.previewCommunity(communityId: 'gone'), _isDissolved);
    await expectLater(
      api.previewCommunity(communityId: 'nope'),
      _throwsUsir('USIR_COMMUNITY_NOT_FOUND', ErrorKind.notFound),
    );
    await expectLater(
      api.openCommunity(communityId: 'hike'),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
  });

  test('the list and the preview follow what the owner changes', () async {
    final api = MockCommunitiesApi();
    final id = await api.createCommunity(
      community: const NewCommunity(name: '读书会', joinMode: JoinMode.open),
    );
    final community = api.community(id)!;
    for (final change in const [
      CommunityChange.name(name: '新的名字'),
      CommunityChange.joinQuestion(question: '为什么想加入？'),
    ]) {
      await community.change(change: change);
    }
    expect(api.communities.single.name, '新的名字');
    final preview = await api.previewCommunity(communityId: id);
    expect(preview.name, '新的名字');
    // Only who applies is asked.
    for (final (mode, question) in [
      (JoinMode.open, null),
      (JoinMode.approval, '为什么想加入？'),
      (JoinMode.invite, null),
    ]) {
      await community.change(change: CommunityChange.joinMode(joinMode: mode));
      final preview = await api.previewCommunity(communityId: id);
      expect((preview.joinMode, preview.joinQuestion), (mode, question));
    }
  });

  test('who joins again may do what the settings allow', () async {
    const upload = CommunityAction.uploadFile;
    const post = CommunityAction.postInChat;
    final left = _view('o', 'O', const CommunityState.left());
    for (final (uploaders, muted, allowed) in [
      (FileUploaders.members, false, [upload, post]),
      (FileUploaders.admins, false, [post]),
      (FileUploaders.members, true, <CommunityAction>[]),
    ]) {
      final community = MockCommunity(
        MockCommunity.copyView(
          left,
          settings: MockCommunity.copySettings(
            MockCommunity.defaultSettings,
            fileUploaders: uploaders,
          ),
          hints: [if (muted) const CommunityHint.mutedAll()],
        ),
      );
      final api = MockCommunitiesApi(communities: [community]);
      await api.joinCommunity(communityId: 'o');
      final actions = community.current.actions;
      expect([upload, post].where(actions.contains), allowed);
      expect(actions, contains(CommunityAction.leave));
    }
  });

  test('a nickname is back after leaving and joining again', () async {
    final community = MockCommunity(
      _view('o', 'O', const CommunityState.member()),
    );
    final api = MockCommunitiesApi(communities: [community]);
    await community.setNickname(nickname: '小雨');
    await api.leaveCommunity(communityId: 'o');
    await api.joinCommunity(communityId: 'o');
    expect(community.current.nickname, '小雨');
  });

  test('joining an open community, and again', () async {
    final api = MockCommunitiesApi(
      previews: {
        'open': _preview('open', '摄影', JoinMode.open),
        'apply': _preview('apply', '登山', JoinMode.approval),
        'invite': _preview('invite', '小组', JoinMode.invite),
      },
      previewErrors: {'far': MockCommunityErrors.remoteUnreachable},
    );
    final batches = <List<CommunityListDiff>>[];
    final subscription = api.communityList().listen(batches.add);
    await api.joinCommunity(communityId: 'open');
    await pumpEventQueue();
    final view = (batches.last.single as CommunityListDiff_Insert).item;
    expect(view.state, const CommunityState.member());
    expect(view.role, CommunityRole.member);
    expect(view.serverName, 'hs2.usir.test');
    expect(
      view.channels.every((c) => c.access is ChannelAccess_Joined),
      isTrue,
    );

    final count = batches.length;
    await api.joinCommunity(communityId: 'open');
    await pumpEventQueue();
    expect(batches, hasLength(count));

    for (final id in ['apply', 'invite']) {
      await expectLater(
        api.joinCommunity(communityId: id),
        _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
      );
    }
    await expectLater(
      api.joinCommunity(communityId: 'far'),
      _throwsUsir('USIR_COMMUNITY_REMOTE_UNREACHABLE', ErrorKind.unavailable),
    );
    await expectLater(
      api.joinCommunity(communityId: 'nope'),
      _throwsUsir('USIR_COMMUNITY_NOT_FOUND', ErrorKind.notFound),
    );
    expect(_ids(api.communities), ['open']);
    await subscription.cancel();
  });

  test('joining accepts an invitation', () async {
    final invited = MockCommunity(
      _view(
        'group',
        '小组',
        const CommunityState.invited(),
        mode: JoinMode.invite,
      ),
    );
    final api = MockCommunitiesApi(communities: [invited]);
    await api.joinCommunity(communityId: 'group');
    expect(invited.current.state, const CommunityState.member());
    expect(invited.current.actions, contains(CommunityAction.postInChat));
    expect(invited.current.channels.single.access, isA<ChannelAccess_Joined>());

    // Banned, or waiting for approval: the server says no.
    final banned = MockCommunity(
      _view('x', 'X', const CommunityState.banned(byOperator: false)),
    );
    final applied = MockCommunity(
      _view('y', 'Y', const CommunityState.applied(), mode: JoinMode.approval),
    );
    final more = MockCommunitiesApi(communities: [banned, applied]);
    for (final id in ['x', 'y']) {
      await expectLater(
        more.joinCommunity(communityId: id),
        _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
      );
    }
  });

  test('a removed account may join or apply again, a banned one not', () async {
    final open = MockCommunity(
      _view('o', 'O', const CommunityState.removed(byOperator: false)),
    );
    final approval = MockCommunity(
      _view(
        'a',
        'A',
        const CommunityState.removed(byOperator: false),
        mode: JoinMode.approval,
      ),
    );
    final banned = MockCommunity(
      _view(
        'b',
        'B',
        const CommunityState.banned(byOperator: false),
        mode: JoinMode.approval,
      ),
    );
    final api = MockCommunitiesApi(communities: [open, approval, banned]);
    await api.joinCommunity(communityId: 'o');
    expect(open.current.state, const CommunityState.member());
    await api.applyToCommunity(communityId: 'a', answer: '再试一次');
    expect(approval.current.state, const CommunityState.applied());
    expect(api.answers['a'], '再试一次');
    await expectLater(
      api.applyToCommunity(communityId: 'b'),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );
    expect(
      banned.current.state,
      const CommunityState.banned(byOperator: false),
    );
  });

  test('applying with the answer, and again', () async {
    final api = MockCommunitiesApi(
      previews: {
        'hike': _preview('hike', '登山', JoinMode.approval),
        'open': _preview('open', '摄影', JoinMode.open),
      },
    );
    final batches = <List<CommunityListDiff>>[];
    final subscription = api.communityList().listen(batches.add);
    await api.applyToCommunity(communityId: 'hike', answer: '爬过黄山');
    await pumpEventQueue();
    final view = (batches.last.single as CommunityListDiff_Insert).item;
    expect(view.state, const CommunityState.applied());
    expect(view.actions, isEmpty);
    // The preview has no channels, so an applicant knows none.
    expect(view.channels, isEmpty);
    expect(view.settings!.joinQuestion, '为什么想加入？');
    expect(api.answers['hike'], '爬过黄山');

    final count = batches.length;
    await api.applyToCommunity(communityId: 'hike', answer: '再说一遍');
    await pumpEventQueue();
    expect(batches, hasLength(count));
    expect(api.answers['hike'], '再说一遍');

    await expectLater(
      api.applyToCommunity(communityId: 'open'),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );

    // Turned down: the application can be made again.
    final community = api.community('hike')!;
    community.current = MockCommunity.copyView(
      community.current,
      state: const CommunityState.rejected(),
      reason: () => '名额满了',
    );
    await api.applyToCommunity(communityId: 'hike', answer: '还想来');
    expect(community.current.state, const CommunityState.applied());
    expect(community.current.reason, isNull);
    expect(api.answers['hike'], '还想来');
    await subscription.cancel();
  });

  test('leaving moves the community out of the members, once', () async {
    final api = MockCommunitiesApi(
      communities: [
        MockCommunity(_view('a', 'A 登山', const CommunityState.member())),
        MockCommunity(_view('b', 'B 读书', const CommunityState.member())),
        MockCommunity(
          _view(
            'own',
            'O 自己的',
            const CommunityState.member(),
            role: CommunityRole.owner,
          ),
        ),
      ],
    );
    final batches = <List<CommunityListDiff>>[];
    final subscription = api.communityList().listen(batches.add);
    await pumpEventQueue();
    expect(_ids(api.communities), ['a', 'b', 'own']);

    await api.leaveCommunity(communityId: 'a');
    await pumpEventQueue();
    expect(batches.last.first, const CommunityListDiff.remove(index: 0));
    expect(_ids(api.communities), ['b', 'own', 'a']);
    final left = api.communities.last;
    expect(left.state, const CommunityState.left());
    expect(left.actions, isEmpty);
    expect(left.channels.single.access, const ChannelAccess.notJoined());

    final count = batches.length;
    await api.leaveCommunity(communityId: 'a');
    await pumpEventQueue();
    expect(batches, hasLength(count));

    // The owner cannot leave, and nothing changes: no channel is left.
    final owned = api.community('own')!.current;
    final before = batches.length;
    await expectLater(
      api.leaveCommunity(communityId: 'own'),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );
    await pumpEventQueue();
    expect(batches, hasLength(before));
    final after = api.community('own')!.current;
    expect(after.state, const CommunityState.member());
    expect(
      [for (final c in after.channels) c.access],
      [for (final c in owned.channels) c.access],
    );
    expect(after.actions, owned.actions);
    await expectLater(
      api.leaveCommunity(communityId: 'nope'),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await subscription.cancel();
  });

  test('the view says since when', () async {
    var now = 1000;
    final api = MockCommunitiesApi(
      previews: {
        'hike': _preview('hike', '登山', JoinMode.approval),
        'open': _preview('open', '摄影', JoinMode.open),
      },
      clock: () => now,
    );
    int? since(String id) => api.community(id)!.current.sinceMs;
    await api.applyToCommunity(communityId: 'hike');
    expect(since('hike'), 1000);
    now = 2000;
    // Applying again changes nothing while the application waits.
    await api.applyToCommunity(communityId: 'hike');
    expect(since('hike'), 1000);
    await api.leaveCommunity(communityId: 'hike');
    expect(since('hike'), 2000);
    now = 3000;
    await api.applyToCommunity(communityId: 'hike');
    expect(since('hike'), 3000);

    // None for a member.
    await api.joinCommunity(communityId: 'open');
    expect(since('open'), isNull);
    await api.leaveCommunity(communityId: 'open');
    expect(since('open'), 3000);
    await api.joinCommunity(communityId: 'open');
    expect(since('open'), isNull);
  });

  test('a join between servers may be undone', () async {
    final api = MockCommunitiesApi(
      previews: {'open': _preview('open', '摄影', JoinMode.open)},
      clock: () => 1000,
    );
    expect(() => api.undoJoin('open'), throwsStateError);
    await api.joinCommunity(communityId: 'open');
    api.undoJoin('open', limit: JoinLimit.members, max: 5000);
    final view = api.communities.single;
    expect(
      view.state,
      const CommunityState.joinUndone(limit: JoinLimit.members, max: 5000),
    );
    expect(view.sinceMs, 1000);
    expect(view.actions, isEmpty);
    expect(
      view.channels.every((c) => c.access is ChannelAccess_NotJoined),
      isTrue,
    );
    // Leaving has nothing to leave; joining may work later.
    await api.leaveCommunity(communityId: 'open');
    expect(api.communities.single.state, isA<CommunityState_JoinUndone>());
    await api.joinCommunity(communityId: 'open');
    expect(api.communities.single.state, const CommunityState.member());
  });

  test('a server that blocks another one or the community', () async {
    const codes = {
      CommunityBlock.communityHere: 'USIR_GOVERNANCE_COMMUNITY_BLOCKED',
      CommunityBlock.serverHere: 'USIR_GOVERNANCE_SERVER_BLOCKED',
      CommunityBlock.serverThere: 'USIR_GOVERNANCE_SERVER_BLOCKED',
    };
    expect(codes.keys, CommunityBlock.values);
    for (final MapEntry(key: block, value: code) in codes.entries) {
      final api = MockCommunitiesApi(
        previews: {'open': _preview('open', '摄影', JoinMode.open)},
        clock: () => 1000,
      );
      expect(() => api.block('open', block), throwsStateError);
      await api.joinCommunity(communityId: 'open');
      api.block('open', block);
      final view = api.communities.single;
      expect(view.state, CommunityState.blocked(block: block));
      expect(view.sinceMs, 1000);
      expect(view.actions, isEmpty);
      // What the phone holds stays.
      expect(view.channels, hasLength(3));
      for (final channel in view.channels) {
        expect(channel.access, const ChannelAccess.notJoined());
      }

      final refused = _throwsUsir(code, ErrorKind.forbidden);
      final preview = api.previewCommunity(communityId: 'open');
      if (block == CommunityBlock.serverThere) {
        // That server does not know who asks.
        expect((await preview).name, '摄影');
      } else {
        await expectLater(preview, refused);
      }
      await expectLater(api.joinCommunity(communityId: 'open'), refused);
      await expectLater(api.applyToCommunity(communityId: 'open'), refused);
      await api.leaveCommunity(communityId: 'open');
      expect(api.communities.single.state, view.state);
    }
  });

  test('only members have the link to pass on', () async {
    final api = MockCommunitiesApi(
      previews: {
        'open': _preview('open', '摄影', JoinMode.open),
        'hike': _preview('hike', '登山', JoinMode.approval),
      },
    );
    String? link(String id) => api.community(id)!.current.link;
    await api.joinCommunity(communityId: 'open');
    expect(
      link('open'),
      'https://${UsirConstants.websiteDomain}/c#hs2.usir.test/open',
    );
    await api.applyToCommunity(communityId: 'hike');
    expect(link('hike'), isNull);
    api.receiveInvitation('hike');
    expect(link('hike'), isNull);
    await api.leaveCommunity(communityId: 'open');
    expect(link('open'), isNull);
    await api.joinCommunity(communityId: 'open');
    expect(
      link('open'),
      'https://${UsirConstants.websiteDomain}/c#hs2.usir.test/open',
    );
    final own = await api.createCommunity(
      community: const NewCommunity(name: '读书', joinMode: JoinMode.invite),
    );
    expect(
      link(own),
      'https://${UsirConstants.websiteDomain}/c#usir.test/$own',
    );
  });

  test('leaving withdraws an application', () async {
    final api = MockCommunitiesApi(
      previews: {'hike': _preview('hike', '登山', JoinMode.approval)},
    );
    await api.applyToCommunity(communityId: 'hike');
    await api.leaveCommunity(communityId: 'hike');
    expect(api.communities.single.state, const CommunityState.left());
    // And may apply again.
    await api.applyToCommunity(communityId: 'hike');
    expect(api.communities.single.state, const CommunityState.applied());
  });

  test('an invitation that ends takes the community off the list', () async {
    final api = MockCommunitiesApi(
      previews: {'hike': _preview('hike', '登山', JoinMode.approval)},
    );
    final local = <CommunityView>[];
    final subscription = api.communityList().listen((b) => _apply(local, b));
    for (final declined in [true, false]) {
      api.receiveInvitation('hike');
      await pumpEventQueue();
      final view = local.single;
      expect(view.state, const CommunityState.invited());
      expect((view.name, view.joinMode), ('登山', JoinMode.approval));
      expect(view.serverName, 'hs2.usir.test');
      expect(view.avatar, isNull);
      expect(view.sinceMs, isNull);
      expect(view.channels, isEmpty);
      expect(view.actions, isEmpty);

      // Who has the community open sees it end.
      final opened = await api.openCommunity(communityId: 'hike');
      final states = <CommunityState>[];
      final views = opened.view().listen((v) => states.add(v.state));
      if (declined) {
        await api.leaveCommunity(communityId: 'hike');
      } else {
        api.endInvitation('hike');
      }
      await pumpEventQueue();
      expect(local, isEmpty);
      expect(states, const [CommunityState.invited(), CommunityState.left()]);
      await expectLater(
        api.openCommunity(communityId: 'hike'),
        _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
      );
      await views.cancel();
    }
    expect(() => api.endInvitation('hike'), throwsStateError);
    expect(() => api.receiveInvitation('nope'), throwsStateError);
    await subscription.cancel();
  });

  test('the user deletes a community from the phone', () async {
    final api = MockCommunitiesApi(
      previews: {
        for (final (id, mode) in [
          ('open', JoinMode.open),
          ('hike', JoinMode.approval),
          ('club', JoinMode.invite),
        ])
          id: _preview(id, id, mode),
      },
    );
    final local = <CommunityView>[];
    final subscription = api.communityList().listen((b) => _apply(local, b));
    Future<void> forget(String id) => api.forgetCommunity(communityId: id);
    final isGone = _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound);
    await expectLater(forget('open'), isGone);

    // Whoever is in it or waits for something there leaves first.
    await api.joinCommunity(communityId: 'open');
    await api.applyToCommunity(communityId: 'hike');
    api.receiveInvitation('club');
    for (final id in ['open', 'hike', 'club']) {
      await expectLater(
        forget(id),
        _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
      );
    }
    await pumpEventQueue();
    expect(_ids(local), ['open', 'club', 'hike']);

    final opened = await api.openCommunity(communityId: 'open');
    final states = <CommunityState>[];
    final views = opened.view().listen((view) => states.add(view.state));
    api.block('open', CommunityBlock.serverHere);
    await pumpEventQueue();
    await forget('open');
    await pumpEventQueue();
    expect(_ids(local), ['club', 'hike']);
    expect(states.last, const CommunityState.left());
    await expectLater(api.openCommunity(communityId: 'open'), isGone);
    await expectLater(forget('open'), isGone);
    await views.cancel();

    // The account can come back, to a community that is new to the phone.
    await api.leaveCommunity(communityId: 'hike');
    await forget('hike');
    expect((await api.previewCommunity(communityId: 'hike')).name, 'hike');
    await api.applyToCommunity(communityId: 'hike');
    api.receiveInvitation('hike');
    await api.joinCommunity(communityId: 'hike');
    await pumpEventQueue();
    expect(_ids(local), ['hike', 'club']);
    final before = api.community('hike');
    await api.leaveCommunity(communityId: 'hike');
    await forget('hike');
    api.receiveInvitation('hike');
    await pumpEventQueue();
    expect(_ids(local), ['club', 'hike']);
    expect(local.last.state, const CommunityState.invited());
    expect(local.last.channels, isEmpty);
    expect(api.community('hike'), isNot(same(before)));
    await subscription.cancel();
  });

  test('a deleted community takes nobody in whom it did not before', () async {
    for (final (state, refused) in [
      (
        const CommunityState.banned(byOperator: false),
        _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
      ),
      (
        const CommunityState.blocked(block: CommunityBlock.serverThere),
        _throwsUsir('USIR_GOVERNANCE_SERVER_BLOCKED', ErrorKind.forbidden),
      ),
      (const CommunityState.dissolved(atMs: 1000), _isDissolved),
    ]) {
      final api = MockCommunitiesApi(
        communities: [MockCommunity(_view('a', 'A 登山', state))],
      );
      await api.forgetCommunity(communityId: 'a');
      await expectLater(api.joinCommunity(communityId: 'a'), refused);
      expect(api.communities, isEmpty);
    }
    for (final state in const [
      CommunityState.left(),
      CommunityState.removed(byOperator: false),
      CommunityState.rejected(),
      CommunityState.joinUndone(),
    ]) {
      final api = MockCommunitiesApi(
        communities: [MockCommunity(_view('a', 'A 登山', state))],
      );
      await api.forgetCommunity(communityId: 'a');
      expect(api.communities, isEmpty);
      await api.joinCommunity(communityId: 'a');
      expect(api.communities.single.state, const CommunityState.member());
      expect(api.communities.single.channels, hasLength(3));
    }
  });

  test('an invitation says who sent it, as long as it stands', () async {
    const wang = CommunityInviter(handle: 'wang', displayName: '老王');
    const nameless = CommunityInviter(handle: 'li');
    final api = MockCommunitiesApi(
      communities: [
        MockCommunity(_view('a', 'A 登山', const CommunityState.left())),
      ],
      previews: {'open': _preview('open', '摄影', JoinMode.open)},
    );
    for (final id in ['a', 'open']) {
      CommunityInviter? by() => api.community(id)!.current.invitedBy;
      api.receiveInvitation(id, by: wang);
      expect(by(), wang);
      // Another admin invites the account once more, or one that this
      // device does not know.
      api.receiveInvitation(id, by: nameless);
      expect(by(), nameless);
      api.receiveInvitation(id);
      expect(by(), isNull);
      api.receiveInvitation(id, by: wang);
      await api.joinCommunity(communityId: id);
      expect(by(), isNull);
      await api.leaveCommunity(communityId: id);
      expect(by(), isNull);
      api.receiveInvitation(id);
      expect(by(), isNull);
    }
  });

  test('accepting an invitation brings the channels and the picture', () async {
    final api = MockCommunitiesApi(
      previews: {'hike': _preview('hike', '登山', JoinMode.approval)},
    );
    // Whoever applied saw the picture before; an invitation gives none.
    await api.applyToCommunity(communityId: 'hike');
    expect(api.communities.single.avatar, _picture);
    await api.leaveCommunity(communityId: 'hike');
    api.receiveInvitation('hike');
    expect(api.communities.single.avatar, isNull);
    await api.joinCommunity(communityId: 'hike');
    final view = api.communities.single;
    expect(view.state, const CommunityState.member());
    expect(view.avatar, _picture);
    expect(view.channels, hasLength(3));
    for (final channel in view.channels) {
      expect(channel.access, isA<ChannelAccess_Joined>());
    }
    expect(() => api.receiveInvitation('hike'), throwsStateError);
  });

  test('a former member keeps the community when an invitation ends', () async {
    final community = MockCommunity(
      _view('a', 'A 登山', const CommunityState.member()),
    );
    final api = MockCommunitiesApi(communities: [community]);
    await api.leaveCommunity(communityId: 'a');
    expect(community.current.sinceMs, isNotNull);
    community.current = MockCommunity.copyView(
      community.current,
      avatar: () => _picture,
      reason: () => '名额满了',
    );
    api.receiveInvitation('a');
    final view = api.communities.single;
    expect(view.state, const CommunityState.invited());
    expect((view.sinceMs, view.reason), (null, null));
    expect(view.avatar, _picture);
    await api.leaveCommunity(communityId: 'a');
    expect(api.communities.single.state, const CommunityState.left());
    expect(api.communities.single.channels, hasLength(1));
    api.receiveInvitation('a');
    await api.joinCommunity(communityId: 'a');
    expect(api.communities.single.avatar, _picture);
  });

  test('only the invited come into a community that is being closed', () async {
    const dissolves = 1798070400000;
    MockCommunity closed(String id, CommunityState state, JoinMode mode) =>
        MockCommunity(_view(id, id, state, mode: mode))
          ..close(dissolvesAtMs: dissolves);
    const left = CommunityState.left();
    final invited = closed(
      'invited',
      const CommunityState.invited(),
      JoinMode.open,
    );
    final api = MockCommunitiesApi(
      communities: [
        closed('left', left, JoinMode.open),
        closed('applied before', left, JoinMode.approval),
        invited,
      ],
      previews: {
        for (final (id, mode) in [
          ('open', JoinMode.open),
          ('approval', JoinMode.approval),
        ])
          id: _preview(id, id, mode, dissolvesAtMs: dissolves),
      },
    );
    for (final id in ['open', 'approval', 'left', 'invited']) {
      final preview = await api.previewCommunity(communityId: id);
      expect(preview.dissolvesAtMs, dissolves, reason: id);
    }
    // Only a member is told in the list.
    expect(api.communities.map((v) => v.dissolvesAtMs), everyElement(isNull));

    final isForbidden = _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden);
    for (final id in ['open', 'left']) {
      await expectLater(api.joinCommunity(communityId: id), isForbidden);
    }
    for (final id in ['approval', 'applied before']) {
      await expectLater(api.applyToCommunity(communityId: id), isForbidden);
    }
    await api.joinCommunity(communityId: 'invited');
    final view = invited.current;
    expect(view.state, const CommunityState.member());
    expect(view.dissolvesAtMs, dissolves);
    expect(view.actions, [CommunityAction.report, CommunityAction.leave]);

    // Everybody else once the operator has taken it back.
    for (final id in ['left', 'applied before', 'invited']) {
      api.community(id)!.close(dissolvesAtMs: null);
    }
    expect(invited.current.actions, contains(CommunityAction.postInChat));
    await api.joinCommunity(communityId: 'left');
    await api.applyToCommunity(communityId: 'applied before');
    expect([
      for (final view in api.communities) view.state,
    ], everyElement(isNot(left)));
  });

  test('a dissolved community stays in the list as it was', () async {
    final dissolved = MockCommunity(
      _view('old', '旧社群', const CommunityState.dissolved(atMs: 1000)),
    );
    final api = MockCommunitiesApi(communities: [dissolved]);
    await expectLater(api.joinCommunity(communityId: 'old'), _isDissolved);
    await expectLater(api.previewCommunity(communityId: 'old'), _isDissolved);
    await api.leaveCommunity(communityId: 'old');
    expect(() => api.receiveInvitation('old'), throwsStateError);
    expect(
      api.communities.single.state,
      const CommunityState.dissolved(atMs: 1000),
    );
  });

  test('a community may be dissolved without anybody knowing when', () async {
    final community = MockCommunity(
      _view('a', 'A 登山', const CommunityState.member()),
      clock: () => 1000,
    );
    final api = MockCommunitiesApi(communities: [community]);
    community.out(const CommunityState.dissolved());
    final view = api.communities.single;
    expect(
      (view.state, view.sinceMs),
      (const CommunityState.dissolved(), null),
    );
    expect((view.name, view.channels.length), ('A 登山', 1));
    community.out(const CommunityState.dissolved(atMs: 500));
    expect(api.communities.single.sinceMs, 500);
  });

  test('the batches rebuild the list in order', () async {
    final api = MockCommunitiesApi(
      communities: [
        MockCommunity(_view('b', 'B 读书', const CommunityState.member())),
        MockCommunity(_view('d', 'D 跑步', const CommunityState.left())),
      ],
      previews: {
        'a': _preview('a', 'A 登山', JoinMode.open),
        'c': _preview('c', 'C 摄影', JoinMode.approval),
      },
    );
    final local = <CommunityView>[];
    final subscription = api.communityList().listen((b) => _apply(local, b));
    await api.joinCommunity(communityId: 'a');
    await api.applyToCommunity(communityId: 'c');
    await api.createCommunity(
      community: const NewCommunity(name: 'E 新建', joinMode: JoinMode.invite),
    );
    await api.leaveCommunity(communityId: 'b');
    final removed = api.community('a')!;
    removed.current = MockCommunity.copyView(
      removed.current,
      state: const CommunityState.removed(byOperator: true),
    );
    await pumpEventQueue();

    expect(_ids(local), _ids(api.communities));
    expect(_ids(local).first, startsWith('mock-community-'));
    expect(_ids(local).skip(1), ['a', 'b', 'c', 'd']);
    expect(local[1].state, const CommunityState.removed(byOperator: true));
    await subscription.cancel();
  });
}
