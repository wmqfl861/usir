// SPDX-License-Identifier: AGPL-3.0-only

// Managing a community in the mock of Community, as
// core/usir-ffi/src/api/community.rs documents: a change shows in the view
// and the lists, or fails with why and changes nothing; the user can do
// only what the role allows; while the community's server says nothing, a
// change is unconfirmed; and who is removed or banned is gone from the
// lists.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

const _me = '@me:usir.test';
const _ann = '@ann:usir.test';
const _bob = '@bob:hs2.usir.test';
const _carol = '@carol:usir.test';
const _eve = '@eve:usir.test';
const _owner = '@owner:usir.test';
const _stranger = '@stranger:hs2.usir.test';
const _now = 1797465600000;
const _later = _now + 600000;

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

final _isForbidden = _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden);
final _isInvalid = _throwsUsir(
  'USIR_CLIENT_INVALID_INPUT',
  ErrorKind.invalidInput,
);
final _isNotFound = _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound);
final _isOverTheLimit = _throwsUsir(
  'USIR_COMMUNITY_LIMIT_EXCEEDED',
  ErrorKind.forbidden,
);
final _isUnsupported = _throwsUsir(
  'USIR_COMMUNITY_UNSUPPORTED_CHANGE',
  ErrorKind.forbidden,
);

/// A community that the user just created, with Ann on its server and Bob
/// on another.
Future<MockCommunity> _mine([JoinMode mode = JoinMode.open]) async {
  final api = MockCommunitiesApi(clock: () => _now);
  final id = await api.createCommunity(
    community: NewCommunity(name: '读书会', joinMode: mode),
  );
  return api.community(id)!
    ..memberJoined(_ann, name: 'Ann')
    ..memberJoined(_bob, name: 'Bob');
}

/// Somebody else's community that asks for approval, where the user has
/// [role] and Eve is an admin.
Future<MockCommunity> _theirs(CommunityRole role) async {
  final mine = await _mine(JoinMode.approval);
  final view = MockCommunity.copyView(
    mine.current,
    role: role,
    actions: MockCommunity.actionsFor(role, JoinMode.approval),
  );
  return MockCommunity(view, clock: () => _now)
    ..memberJoined(_owner, name: 'Owner', role: CommunityRole.owner)
    ..memberJoined(_eve, name: 'Eve', role: CommunityRole.admin)
    ..memberJoined(_me, name: 'Me', role: role)
    ..memberJoined(_ann, name: 'Ann')
    ..memberJoined(_bob, name: 'Bob');
}

/// Makes a change that is in effect afterwards.
Future<void> _apply(MockCommunity community, CommunityChange change) async =>
    expect(
      await community.change(change: change),
      ChangeEffect.applied,
      reason: '$change',
    );

MemberEntry _member(MockCommunity community, String user) =>
    community.memberList.singleWhere((m) => m.userId == user);

List<String> _channels(MockCommunity community) => [
  for (final c in community.current.channels) c.name,
];

String _key(MockCommunity community, String name) =>
    community.current.channels.singleWhere((c) => c.name == name).key;

/// What a listener of the lists sees now: how many items each has.
class _Lists {
  _Lists(MockCommunity community) {
    community.applications().listen((batch) {
      for (final diff in batch) {
        applications = switch (diff) {
          ApplicationListDiff_Reset(:final items) => items.length,
          ApplicationListDiff_Insert() => applications + 1,
          ApplicationListDiff_Update() => applications,
          ApplicationListDiff_Remove() => applications - 1,
        };
      }
    });
    community.waiting().listen((batch) {
      for (final diff in batch) {
        waiting = switch (diff) {
          WaitingListDiff_Reset(:final items) => items.length,
          WaitingListDiff_Insert() => waiting + 1,
          WaitingListDiff_Update() => waiting,
          WaitingListDiff_Remove() => waiting - 1,
        };
      }
    });
    community.banned().listen((batch) {
      for (final diff in batch) {
        switch (diff) {
          case BannedListDiff_Reset(:final items):
            banned = [for (final b in items) b.userId];
          case BannedListDiff_Insert(:final index, :final item):
            banned.insert(index, item.userId);
          case BannedListDiff_Update(:final index, :final item):
            banned[index] = item.userId;
          case BannedListDiff_Remove(:final index):
            banned.removeAt(index);
        }
      }
    });
  }

  int applications = -1;
  int waiting = -1;
  List<String> banned = ['?'];
}

const _carolApplies = JoinApplication(
  userId: _carol,
  displayName: 'Carol',
  appliedAtMs: _now - 1000,
);

const _annWaits = WaitingMember(
  userId: _ann,
  displayName: 'Ann',
  sinceMs: _now - 3600000,
  channels: ['files'],
  continuedHere: false,
  identityChanged: false,
);

void main() {
  setUpAll(installThrowingCore);

  test('the profile and the settings show in the view', () async {
    final community = await _mine();
    CommunityView view() => community.current;
    await _apply(community, const CommunityChange.name(name: ' 新的名字 '));
    expect(view().name, '新的名字');
    await _apply(
      community,
      const CommunityChange.description(description: ' 一起读书 '),
    );
    expect(view().description, '一起读书');
    for (final none in [null, ' ']) {
      await _apply(community, CommunityChange.description(description: none));
      expect(view().description, null);
    }

    const picture = CommunityChange.picture(path: '/picture.jpg');
    await _apply(community, picture);
    final first = view().avatar;
    expect(first, startsWith('mxc://usir.test/'));
    await _apply(community, picture);
    expect(view().avatar, isNot(first));
    for (final _ in [1, 2]) {
      await _apply(community, const CommunityChange.picture());
      expect(view().avatar, isNull);
    }

    expect(view().settings, MockCommunity.defaultSettings);
    await _apply(community, const CommunityChange.retention(days: 30));
    expect(view().settings!.retentionDays, 30);
    expect(view().hints.whereType<CommunityHint_Retention>().single.days, 30);
    const off = CommunityHint.historyOffForNewMembers();
    for (final visible in [false, true]) {
      await _apply(community, CommunityChange.historyVisible(visible: visible));
      expect(view().settings!.historyVisible, visible);
      expect(view().hints.contains(off), !visible);
    }
    await _apply(
      community,
      const CommunityChange.fileUploaders(uploaders: FileUploaders.admins),
    );
    expect(view().settings!.fileUploaders, FileUploaders.admins);
    for (final (given, question) in [(' 为什么？ ', '为什么？'), (null, null)]) {
      await _apply(community, CommunityChange.joinQuestion(question: given));
      expect(view().settings!.joinQuestion, question);
    }
    for (final muted in [true, false]) {
      await _apply(community, CommunityChange.muteAll(muted: muted));
      expect(view().hints.contains(const CommunityHint.mutedAll()), muted);
    }
    // One change leaves what the others did.
    expect(view().name, '新的名字');
    expect(view().settings!.retentionDays, 30);
    expect(view().settings!.fileUploaders, FileUploaders.admins);
  });

  test('the community goes into the directory and out again', () async {
    final community = await _mine();
    DirectoryListing? listing() => community.current.settings!.listing;
    // It never was in it.
    await _apply(community, const CommunityChange.unlist());
    expect(listing(), null);
    const list = CommunityChange.list(
      category: 'reading',
      tags: ['读书', ' 上海 '],
      lang: 'zh-Hans',
    );
    await _apply(community, list);
    expect(listing()!.listed, true);
    expect(listing()!.category, 'reading');
    expect(listing()!.tags, ['读书', '上海']);
    expect(listing()!.lang, 'zh-Hans');
    // What it says there stays for the next time.
    await _apply(community, const CommunityChange.unlist());
    expect(listing()!.listed, false);
    expect(listing()!.tags, ['读书', '上海']);

    // A community that only invited people join is not in it.
    await _apply(community, list);
    await _apply(
      community,
      const CommunityChange.joinMode(joinMode: JoinMode.approval),
    );
    expect(listing()!.listed, true);
    await _apply(
      community,
      const CommunityChange.joinMode(joinMode: JoinMode.invite),
    );
    expect(listing()!.listed, false);
    expect(listing()!.category, 'reading');
    await expectLater(community.change(change: list), _isForbidden);
  });

  test('the owner sees what the directory makes of the listing', () async {
    final community = await _mine();
    Future<void> isShown(ListingStatus expected) async =>
        expect(await community.listingStatus(), expected);
    const never = ListingStatus(state: ListingState.notListed());
    await isShown(never);

    // The mock's directory takes it at once, unless the test says otherwise.
    const list = CommunityChange.list(
      category: 'reading',
      tags: ['读书'],
      lang: 'zh-Hans',
    );
    await _apply(community, list);
    const taken = ListingStatus(
      state: ListingState.taken(),
      sinceMs: _now,
      answeredAtMs: _now,
    );
    await isShown(taken);
    const removed = ListingStatus(
      state: ListingState.refused(reason: ListingRefusal.communityRemoved),
      sinceMs: _now,
      answeredAtMs: _later,
    );
    community.directoryAnswer = removed;
    await isShown(removed);
    community.directoryAnswer = null;

    // One that is being closed is not in it meanwhile.
    const out = ListingStatus(
      state: ListingState.notListed(),
      answeredAtMs: _now,
    );
    community.close(dissolvesAtMs: _later);
    await isShown(out);
    community.close(dissolvesAtMs: null);
    await isShown(taken);
    await _apply(community, const CommunityChange.unlist());
    await isShown(out);

    community.listingStatusError = MockDirectoryApi.unavailable;
    await expectLater(
      community.listingStatus(),
      _throwsUsir('USIR_DIRECTORY_UNAVAILABLE', ErrorKind.unavailable),
    );
    // It is the owner's alone to know.
    final asAdmin = await _theirs(CommunityRole.admin);
    await expectLater(asAdmin.listingStatus(), _isForbidden);
  });

  test('applications count only while the community takes them', () async {
    final community = await _mine(JoinMode.approval)
      ..receiveApplication(_carolApplies);
    final lists = _Lists(community);
    await pumpEventQueue();
    expect((community.current.applications, lists.applications), (1, 1));
    // The applicant still waits when the owner changes it back.
    for (final (mode, count) in [
      (JoinMode.invite, 0),
      (JoinMode.approval, 1),
    ]) {
      await _apply(community, CommunityChange.joinMode(joinMode: mode));
      await pumpEventQueue();
      expect(
        (community.current.applications, lists.applications),
        (count, count),
      );
    }
  });

  test('asking for approval encrypts, for good', () async {
    final community = await _mine();
    final lists = _Lists(community);
    community.receiveApplication(_carolApplies);
    await pumpEventQueue();
    expect(lists.applications, 0);
    const encrypted = CommunityHint.encryption(encrypted: true);
    expect(community.current.hints, isNot(contains(encrypted)));
    await _apply(
      community,
      const CommunityChange.joinMode(joinMode: JoinMode.approval),
    );
    expect(community.current.joinMode, JoinMode.approval);
    expect(community.current.hints, contains(encrypted));
    expect(
      community.current.actions,
      MockCommunity.actionsFor(CommunityRole.owner, JoinMode.approval),
    );
    await pumpEventQueue();
    expect(lists.applications, 1);
    await expectLater(
      community.change(
        change: const CommunityChange.joinMode(joinMode: JoinMode.open),
      ),
      _isUnsupported,
    );
    expect(community.current.joinMode, JoinMode.approval);
  });

  test('channels are added, renamed, moved and removed', () async {
    final community = await _mine();
    await _apply(community, const CommunityChange.addChannel(name: ' 新书 '));
    expect(_channels(community), ['综合聊天', '群公告', '群文件', '新书']);
    final key = _key(community, '新书');
    final added = community.current.channels.last;
    expect(added.kind, ChannelKind.chat);
    expect(added.access, isA<ChannelAccess_Joined>());
    expect(await community.openChannel(key: key), isNotNull);

    await _apply(
      community,
      CommunityChange.renameChannel(key: key, name: '旧书'),
    );
    // Channels of any kind get names and places.
    await _apply(
      community,
      CommunityChange.renameChannel(key: 'announcements', name: '通知'),
    );
    await _apply(community, CommunityChange.moveChannel(key: key, position: 1));
    expect(_channels(community), ['综合聊天', '旧书', '通知', '群文件']);
    await _apply(
      community,
      const CommunityChange.moveChannel(key: 'general', position: 99),
    );
    expect(_channels(community), ['旧书', '通知', '群文件', '综合聊天']);
    expect([for (final c in community.current.channels) c.order], [0, 1, 2, 3]);

    // The unread messages of a channel go with it.
    community.current = MockCommunity.copyView(
      community.current,
      unread: 7,
      channels: [
        for (final c in community.current.channels)
          MockCommunity.copyChannel(c, unread: c.key == key ? 5 : 0),
      ],
    );
    await _apply(community, CommunityChange.removeChannel(key: key));
    expect(_channels(community), ['通知', '群文件', '综合聊天']);
    expect(community.current.unread, 0);

    for (final change in [
      CommunityChange.renameChannel(key: key, name: '新书'),
      CommunityChange.moveChannel(key: key, position: 0),
      CommunityChange.removeChannel(key: key),
    ]) {
      await expectLater(community.change(change: change), _isNotFound);
    }
    for (final kept in ['announcements', 'files']) {
      await expectLater(
        community.change(change: CommunityChange.removeChannel(key: kept)),
        _isUnsupported,
      );
    }
    for (var n = _channels(community).length; n < 30; n++) {
      await _apply(community, CommunityChange.addChannel(name: '频道 $n'));
    }
    await expectLater(
      community.change(change: const CommunityChange.addChannel(name: '再一个')),
      throwsA(MockCommunityErrors.overLimit('channels', 30)),
    );
    expect({for (final c in community.current.channels) c.key}, hasLength(30));
  });

  test('texts, lists and numbers have bounds', () async {
    final community = await _mine(JoinMode.approval);
    CommunityChange list({
      String category = 'reading',
      List<String> tags = const ['读书'],
      String lang = 'zh',
    }) => CommunityChange.list(category: category, tags: tags, lang: lang);
    // Characters count, not UTF-16 units.
    String long(int length) => '📚' * length;
    List<String> tags(int count) => [for (var n = 0; n < count; n++) '标签$n'];
    for (final change in [
      CommunityChange.name(name: long(64)),
      CommunityChange.description(description: long(1000)),
      CommunityChange.addChannel(name: long(64)),
      CommunityChange.renameChannel(key: 'general', name: long(64)),
      CommunityChange.joinQuestion(question: long(500)),
      const CommunityChange.retention(days: 7),
      const CommunityChange.retention(days: 365),
      const CommunityChange.mute(userId: _ann, untilMs: _now + 1),
      list(tags: [long(32)]),
      list(tags: tags(5)),
      list(category: 'a${'_' * 31}', lang: 'zh-Hans-CN'),
    ]) {
      await _apply(community, change);
    }
    final before = community.current;
    for (final change in [
      const CommunityChange.name(name: ' '),
      CommunityChange.name(name: long(65)),
      CommunityChange.description(description: long(1001)),
      const CommunityChange.addChannel(name: ''),
      CommunityChange.addChannel(name: long(65)),
      const CommunityChange.renameChannel(key: 'general', name: ' '),
      CommunityChange.renameChannel(key: 'general', name: long(65)),
      const CommunityChange.joinQuestion(question: ' '),
      CommunityChange.joinQuestion(question: long(501)),
      const CommunityChange.mute(userId: _ann, untilMs: _now),
      list(tags: []),
      list(tags: tags(6)),
      list(tags: ['']),
      list(tags: [long(33)]),
      list(tags: ['读书', ' 读书']),
      list(category: ''),
      list(category: 'Reading'),
      list(category: 'a${'_' * 32}'),
      list(lang: ''),
      list(lang: '中文'),
      list(lang: 'zh${'-abcdefgh' * 4}'),
    ]) {
      await expectLater(
        community.change(change: change),
        _isInvalid,
        reason: '$change',
      );
    }
    for (final days in [6, 366]) {
      await expectLater(
        community.change(change: CommunityChange.retention(days: days)),
        throwsA(MockCommunityErrors.overLimit('retention_days', 365)),
      );
    }
    community.unsupportedPictures.add('/notes.txt');
    // The phone sees that by itself, whether the server answers or not.
    for (final confirms in [true, false]) {
      community.confirmsChanges = confirms;
      await expectLater(
        community.change(
          change: const CommunityChange.picture(path: '/notes.txt'),
        ),
        throwsA(MockCommunityErrors.pictureUnsupported),
      );
    }
    expect(community.unconfirmed, isEmpty);
    expect(community.current, same(before));
  });

  test('admins are appointed and revoked', () async {
    final community = await _mine();
    await _apply(community, const CommunityChange.makeAdmin(userId: _bob));
    // Admins come first.
    expect([for (final m in community.memberList) m.userId], [_me, _bob, _ann]);
    expect(_member(community, _bob).role, CommunityRole.admin);
    expect(_member(community, _bob).actions, [
      MemberAction.remove,
      MemberAction.ban,
      MemberAction.revokeAdmin,
    ]);
    await expectLater(
      community.change(change: const CommunityChange.makeAdmin(userId: _bob)),
      _isForbidden,
    );
    await _apply(community, const CommunityChange.revokeAdmin(userId: _bob));
    expect(_member(community, _bob).role, CommunityRole.member);
    expect(
      _member(community, _bob).actions,
      containsAll([MemberAction.mute, MemberAction.makeAdmin]),
    );
    await expectLater(
      community.change(change: const CommunityChange.revokeAdmin(userId: _bob)),
      _isForbidden,
    );
    await expectLater(
      community.change(
        change: const CommunityChange.makeAdmin(userId: _stranger),
      ),
      _isNotFound,
    );
  });

  test('members are muted for a while', () async {
    final community = await _mine();
    int? mutedUntil() => _member(community, _ann).mutedUntilMs;
    // For who is not muted there is nothing to lift.
    await _apply(community, const CommunityChange.unmute(userId: _ann));
    const mute = CommunityChange.mute(userId: _ann, untilMs: _later);
    await _apply(community, mute);
    expect(mutedUntil(), _later);
    await _apply(community, const CommunityChange.unmute(userId: _ann));
    expect(mutedUntil(), null);
    // Nobody mutes an admin, and a new admin is not muted any more.
    await _apply(community, mute);
    await _apply(community, const CommunityChange.makeAdmin(userId: _ann));
    expect(mutedUntil(), null);
    await expectLater(community.change(change: mute), _isForbidden);
  });

  test('who hands the community over is an ordinary member', () async {
    final community = await _mine(JoinMode.approval)
      ..receiveApplication(_carolApplies)
      ..addWaiting(_annWaits);
    await community.ban(userId: _stranger);
    final lists = _Lists(community);
    final seen = <MemberEntry>[];
    community.members().listen((batch) {
      for (final diff in batch) {
        switch (diff) {
          case MemberListDiff_Reset(:final items):
            seen
              ..clear()
              ..addAll(items);
          case MemberListDiff_Insert(:final index, :final item):
            seen.insert(index, item);
          case MemberListDiff_Update(:final index, :final item):
            seen[index] = item;
          case MemberListDiff_Remove(:final index):
            seen.removeAt(index);
        }
      }
    });
    await pumpEventQueue();
    expect((lists.applications, lists.waiting), (1, 1));
    expect(lists.banned, [_stranger]);
    expect(seen.map((m) => m.userId), [_me, _ann, _bob]);

    // Only to a member on the community's server.
    await expectLater(
      community.change(change: const CommunityChange.transferTo(userId: _bob)),
      _isForbidden,
    );
    await _apply(community, const CommunityChange.transferTo(userId: _ann));
    await pumpEventQueue();
    final view = community.current;
    expect(view.role, CommunityRole.member);
    expect(
      view.actions,
      MockCommunity.actionsFor(CommunityRole.member, JoinMode.approval),
    );
    expect(view.applications, 0);
    expect(view.hints.whereType<CommunityHint_MembersWaiting>(), isEmpty);
    expect((lists.applications, lists.waiting), (0, 0));
    expect(lists.banned, isEmpty);
    // The member list shows no accounts to them, and nothing to do.
    expect(
      [for (final m in seen) (m.displayName, m.role)],
      [
        ('Ann', CommunityRole.owner),
        (null, CommunityRole.member),
        ('Bob', CommunityRole.member),
      ],
    );
    expect(seen.where((m) => m.userId != null || m.actions.isNotEmpty), []);
    expect(seen[1].isMe, true);
    await expectLater(
      community.change(change: const CommunityChange.name(name: '还是我的')),
      _isForbidden,
    );
  });

  test('admins and members make only the changes of their role', () async {
    const everyone = CommunityChange.muteAll(muted: true);
    const mute = CommunityChange.mute(userId: _ann, untilMs: _later);
    const unmute = CommunityChange.unmute(userId: _ann);
    const owners = [
      CommunityChange.name(name: '新的名字'),
      CommunityChange.description(),
      CommunityChange.picture(path: '/picture.jpg'),
      CommunityChange.joinMode(joinMode: JoinMode.invite),
      CommunityChange.retention(days: 30),
      CommunityChange.historyVisible(visible: false),
      CommunityChange.fileUploaders(uploaders: FileUploaders.admins),
      CommunityChange.addChannel(name: '新书'),
      CommunityChange.renameChannel(key: 'general', name: '新书'),
      CommunityChange.moveChannel(key: 'general', position: 1),
      CommunityChange.removeChannel(key: 'general'),
      CommunityChange.makeAdmin(userId: _ann),
      CommunityChange.revokeAdmin(userId: _eve),
      CommunityChange.transferTo(userId: _ann),
      CommunityChange.list(category: 'reading', tags: ['读书'], lang: 'zh'),
      CommunityChange.unlist(),
      CommunityChange.joinQuestion(question: '为什么？'),
      CommunityChange.dissolve(),
    ];
    final admin = await _theirs(CommunityRole.admin);
    final member = await _theirs(CommunityRole.member);
    for (final (community, changes) in [
      (admin, owners),
      (member, [...owners, everyone, mute, unmute]),
    ]) {
      final (view, members) = (community.current, community.memberList);
      for (final change in changes) {
        await expectLater(
          community.change(change: change),
          _isForbidden,
          reason: '$change',
        );
      }
      expect(community.current, same(view));
      expect(community.memberList, members);
    }
    for (final change in [mute, unmute, everyone]) {
      await _apply(admin, change);
    }

    // Nor does an admin touch the owner or another admin.
    for (final user in [_owner, _eve, _me]) {
      await expectLater(admin.removeMember(userId: user), _isForbidden);
      await expectLater(admin.ban(userId: user), _isForbidden);
      await expectLater(
        admin.change(
          change: CommunityChange.mute(userId: user, untilMs: _later),
        ),
        _isForbidden,
      );
    }
    await admin.removeMember(userId: _ann);
    await admin.ban(userId: _bob);
    await admin.unban(userId: _bob);
    await expectLater(member.removeMember(userId: _ann), _isForbidden);
    await expectLater(member.ban(userId: _bob), _isForbidden);
    await expectLater(member.unban(userId: _bob), _isForbidden);
  });

  test('what a server refuses changes nothing', () async {
    final community = await _mine();
    await community.ban(userId: _stranger);
    final (view, members) = (community.current, community.memberList);
    community.changeError = MockCommunityErrors.limitExceeded;
    for (final asked in [
      () => community.change(
        change: const CommunityChange.addChannel(name: '新书'),
      ),
      () => community.removeMember(userId: _ann),
      () => community.ban(userId: _ann),
      () => community.unban(userId: _stranger),
    ]) {
      await expectLater(asked(), _isOverTheLimit);
    }
    expect(community.current, same(view));
    expect(community.memberList, members);
    expect(community.bannedList.single.userId, _stranger);
    // What is so already asks no server.
    await _apply(community, const CommunityChange.name(name: '读书会'));

    community.changeError = null;
    await _apply(community, const CommunityChange.addChannel(name: '新书'));
  });

  test('a change is unconfirmed until the server answers', () async {
    final community = await _mine();
    community.confirmsChanges = false;
    Future<void> unconfirmed(CommunityChange change) async => expect(
      await community.change(change: change),
      ChangeEffect.unconfirmed,
      reason: '$change',
    );
    final view = community.current;
    const retention = CommunityChange.retention(days: 30);
    await unconfirmed(retention);
    await unconfirmed(retention);
    expect(community.unconfirmed, [retention]);
    expect(community.current, same(view));
    // What is so already is in effect, unless it takes back a change that
    // waits.
    await _apply(community, const CommunityChange.muteAll(muted: false));
    await unconfirmed(const CommunityChange.muteAll(muted: true));
    await unconfirmed(const CommunityChange.muteAll(muted: false));
    community.applyUnconfirmed();
    expect(community.unconfirmed, isEmpty);
    expect(community.current.settings!.retentionDays, 30);
    expect(
      community.current.hints,
      isNot(contains(const CommunityHint.mutedAll())),
    );

    // An earlier one may rule a later one out.
    await unconfirmed(const CommunityChange.transferTo(userId: _ann));
    await unconfirmed(const CommunityChange.name(name: '新的名字'));
    // Once the server answers it takes those that wait first.
    community.confirmsChanges = true;
    await _apply(community, const CommunityChange.muteAll(muted: true));
    expect(community.current.role, CommunityRole.member);
    expect(community.current.name, '读书会');
  });

  test('a change rejected late says so until the next one', () async {
    final community = await _mine();
    community.confirmsChanges = false;
    for (final change in [
      const CommunityChange.retention(days: 30),
      const CommunityChange.historyVisible(visible: false),
      const CommunityChange.addChannel(name: '新书'),
    ]) {
      await community.change(change: change);
    }
    community.rejectUnconfirmed(RejectReason.limitExceeded);
    expect(community.unconfirmed, isEmpty);
    List<CommunityPart> rejected() => [
      for (final hint in community.current.hints)
        if (hint is CommunityHint_ChangeRejected) hint.about,
    ];
    expect(rejected(), [CommunityPart.settings, CommunityPart.channels]);
    expect(
      community.current.hints,
      contains(
        const CommunityHint.changeRejected(
          about: CommunityPart.settings,
          reason: RejectReason.limitExceeded,
        ),
      ),
    );
    expect(community.current.settings!.retentionDays, 90);
    expect(_channels(community), hasLength(3));
    community.confirmsChanges = true;
    await _apply(community, const CommunityChange.name(name: '新的名字'));
    await _apply(community, const CommunityChange.muteAll(muted: true));
    expect(rejected(), [CommunityPart.settings, CommunityPart.channels]);
    await _apply(community, const CommunityChange.retention(days: 60));
    expect(rejected(), [CommunityPart.channels]);
  });

  test('members are removed and may come back as ordinary ones', () async {
    final community = await _mine(JoinMode.approval)
      ..addWaiting(_annWaits);
    await _apply(community, const CommunityChange.makeAdmin(userId: _ann));
    await community.removeMember(userId: _ann, reason: '试一试');
    expect([for (final m in community.memberList) m.userId], [_me, _bob]);
    expect(community.waitingList, isEmpty);
    await expectLater(community.removeMember(userId: _ann), _isNotFound);
    community.memberJoined(_ann, name: 'Ann');
    expect(_member(community, _ann).role, CommunityRole.member);

    // An invitation is taken back the same way, and an application is not
    // a membership.
    community
      ..memberInvited(_stranger)
      ..receiveApplication(_carolApplies);
    await community.removeMember(userId: _stranger);
    expect(community.memberList, hasLength(3));
    await expectLater(community.removeMember(userId: _carol), _isNotFound);
    await expectLater(
      community.removeMember(userId: _ann, reason: '长' * 501),
      _isInvalid,
    );
    expect(community.memberList, hasLength(3));
  });

  test('bans keep accounts out until they are lifted', () async {
    final community = await _mine(JoinMode.approval)
      ..receiveApplication(_carolApplies);
    final lists = _Lists(community);
    await pumpEventQueue();
    expect(lists.banned, isEmpty);
    await community.ban(userId: _ann, reason: ' 骚扰 ');
    await community.ban(userId: _carol, reason: ' ');
    await community.ban(userId: _stranger);
    await pumpEventQueue();
    expect(lists.banned, [_stranger, _carol, _ann]);
    expect(
      [for (final b in community.bannedList) (b.displayName, b.reason)],
      [(null, null), ('Carol', null), ('Ann', '骚扰')],
    );
    expect(community.bannedList.last.bannedAtMs, _now);
    expect(community.bannedList.last.bannedBy, _me);
    expect([for (final m in community.memberList) m.userId], [_me, _bob]);
    expect(community.current.applications, 0);
    expect(lists.applications, 0);

    // Nothing more to do to who is banned but to lift the ban.
    await expectLater(community.ban(userId: _ann), _isNotFound);
    await expectLater(community.removeMember(userId: _ann), _isNotFound);
    await community.unban(userId: _carol);
    await pumpEventQueue();
    expect(lists.banned, [_stranger, _ann]);
    await expectLater(community.unban(userId: _carol), _isNotFound);
    await expectLater(
      community.ban(userId: _carol, reason: '长' * 501),
      _isInvalid,
    );
    // A new listener gets the whole list.
    final again = _Lists(community);
    await pumpEventQueue();
    expect(again.banned, [_stranger, _ann]);
  });

  test('a dissolved community offers nothing more', () async {
    final community = await _mine(JoinMode.approval)
      ..receiveApplication(_carolApplies)
      ..addWaiting(_annWaits);
    await community.ban(userId: _stranger);
    final lists = _Lists(community);
    await _apply(community, const CommunityChange.dissolve());
    await pumpEventQueue();
    final view = community.current;
    expect(view.state, const CommunityState.dissolved(atMs: _now));
    expect(view.sinceMs, _now);
    expect(view.actions, isEmpty);
    expect(view.applications, 0);
    expect(view.hints.whereType<CommunityHint_MembersWaiting>(), isEmpty);
    expect(
      view.channels.where((c) => c.access is! ChannelAccess_NotJoined),
      isEmpty,
    );
    expect(community.memberList.where((m) => m.actions.isNotEmpty), isEmpty);
    expect((lists.applications, lists.waiting), (0, 0));
    expect(lists.banned, isEmpty);
    await expectLater(
      community.change(change: const CommunityChange.muteAll(muted: true)),
      _isForbidden,
    );
    await expectLater(community.removeMember(userId: _ann), _isForbidden);
    await expectLater(community.ban(userId: '@x:usir.test'), _isNotFound);
  });

  test('a community that is being closed leaves little to do', () async {
    final community = await _mine(JoinMode.approval)
      ..receiveApplication(_carolApplies)
      ..addWaiting(_annWaits);
    await community.ban(userId: _stranger);
    final lists = _Lists(community);
    await pumpEventQueue();
    List<List<MemberAction>> actions() => [
      for (final member in community.memberList) member.actions,
    ];
    final (before, onMembers) = (community.current, actions());
    expect(onMembers.expand((actions) => actions), isNotEmpty);
    expect((lists.applications, lists.waiting), (1, 1));

    community.close(dissolvesAtMs: _later);
    await pumpEventQueue();
    final view = community.current;
    expect(view.state, const CommunityState.member());
    expect(view.dissolvesAtMs, _later);
    expect(view.actions, [CommunityAction.dissolve, CommunityAction.report]);
    expect(view.applications, 0);
    expect(view.hints.whereType<CommunityHint_MembersWaiting>(), isEmpty);
    expect(actions().expand((actions) => actions), isEmpty);
    expect((lists.applications, lists.waiting), (0, 0));
    expect(lists.banned, isEmpty);
    // The rest is as it was.
    expect(view.settings, before.settings);
    expect(view.channels, before.channels);
    for (final refused in [
      () =>
          community.change(change: const CommunityChange.muteAll(muted: true)),
      () => community.setNickname(nickname: '小雨'),
      () async => (await community.approveApplication(userId: _carol)).wait(),
      () async => (await community.completeInvites(userIds: [_ann])).wait(),
      () async => (await community.invite(userId: '@x:usir.test')).wait(),
      () => community.removeMember(userId: _ann),
      () => community.unban(userId: _stranger),
      community.fileUsage,
    ]) {
      await expectLater(refused(), _isForbidden);
    }

    // The operator takes it back.
    community.close(dissolvesAtMs: null);
    await pumpEventQueue();
    final after = community.current;
    expect(after.dissolvesAtMs, isNull);
    expect(after.actions, before.actions);
    expect(after.applications, 1);
    expect(after.hints, before.hints);
    expect(actions(), onMembers);
    expect((lists.applications, lists.waiting), (1, 1));
    expect(lists.banned, [_stranger]);

    // The owner need not wait for the end.
    community.close(dissolvesAtMs: _later);
    await _apply(community, const CommunityChange.dissolve());
    expect(community.current.state, const CommunityState.dissolved(atMs: _now));
    expect(community.current.dissolvesAtMs, isNull);
  });

  test('only the owner gets to know why it is being closed', () async {
    const words = '群里有三个人冒充客服收押金。';
    for (final role in CommunityRole.values) {
      final community = role == CommunityRole.owner
          ? await _mine(JoinMode.approval)
          : await _theirs(role);
      expect(await community.closing(), isNull);
      community.close(
        dissolvesAtMs: _later,
        reason: ReportReason.scam,
        message: words,
      );
      expect(
        await community.closing(),
        role == CommunityRole.owner
            ? const CommunityClosing(
                sinceMs: _now,
                reason: ReportReason.scam,
                message: words,
              )
            : isNull,
        reason: '$role',
      );
    }
  });

  test('the owner reads what the operator says last', () async {
    final community = await _mine(JoinMode.approval)
      ..close(dissolvesAtMs: _later);
    expect(await community.closing(), const CommunityClosing(sinceMs: _now));
    community.close(dissolvesAtMs: _later, reason: ReportReason.spam);
    expect(
      await community.closing(),
      const CommunityClosing(sinceMs: _now, reason: ReportReason.spam),
    );

    // One that is too old says nothing.
    community.tellsWhyItCloses = false;
    expect(await community.closing(), isNull);
    community.tellsWhyItCloses = true;

    community.closingError = MockErrors.offline;
    await expectLater(community.closing(), throwsA(MockErrors.offline));
    community.closingError = null;

    // Taken back, there is nothing to say any more; nor once it is over.
    community.close(dissolvesAtMs: null);
    expect(await community.closing(), isNull);
    community
      ..close(dissolvesAtMs: _later)
      ..out(const CommunityState.dissolved(atMs: _later));
    expect(await community.closing(), isNull);
  });

  test('members still report and leave while it is being closed', () async {
    for (final role in [CommunityRole.admin, CommunityRole.member]) {
      final community = await _theirs(role)
        ..close(dissolvesAtMs: _later);
      expect(community.current.actions, [
        CommunityAction.report,
        CommunityAction.leave,
      ]);
      expect(community.memberList.where((m) => m.actions.isNotEmpty), isEmpty);
      community.close(dissolvesAtMs: null);
      expect(
        community.current.actions,
        MockCommunity.actionsFor(role, JoinMode.approval),
      );
    }
  });
}
