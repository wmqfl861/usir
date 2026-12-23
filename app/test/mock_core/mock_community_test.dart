// SPDX-License-Identifier: AGPL-3.0-only

// The mock of Community behaves as core/usir-ffi/src/api/community.rs
// documents: streams give the current value first, ordinary members get
// handles without account IDs, also in later changes, approving invites
// into every channel in order, and the waiting list is completed only when
// an admin asks, never as a side effect of another call. Approving and
// completing are tasks: they tell how far they are and can be cancelled,
// and one runs at a time.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

const _me = '@me:usir.test';
const _bob = '@bob:hs2.usir.test';
const _carol = '@carol:usir.test';
const _dan = '@dan:usir.test';
const _now = 1797465600000;

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

ChannelView _channel(
  String key,
  ChannelKind kind,
  int order, {
  bool created = true,
}) => ChannelView(
  key: key,
  name: key,
  kind: kind,
  order: order,
  roomId: created ? '!$key' : null,
  access: created
      ? const ChannelAccess.joined(history: HistoryAccess.full())
      : const ChannelAccess.notJoined(),
  unread: 0,
);

/// A community that asks for approval, as [role] sees it.
CommunityView _view(
  CommunityRole role, {
  JoinMode mode = JoinMode.approval,
  int applications = 0,
}) => CommunityView(
  communityId: 'reading',
  serverName: 'usir.test',
  name: '读书会',
  state: const CommunityState.member(),
  role: role,
  joinMode: mode,
  channels: [
    _channel('general', ChannelKind.chat, 0),
    _channel('announcements', ChannelKind.announcement, 1),
    _channel('files', ChannelKind.files, 2),
    _channel('later', ChannelKind.chat, 3, created: false),
  ],
  unread: 0,
  actions: MockCommunity.actionsFor(role, mode),
  applications: applications,
  hints: const [CommunityHint.encryption(encrypted: true)],
);

MemberEntry _member(
  String handle,
  String user,
  String name,
  CommunityRole role,
) => MemberEntry(
  handle: handle,
  userId: user,
  isMe: false,
  invited: false,
  displayName: name,
  role: role,
  actions: const [],
);

final _members = [
  _member('h-owner', '@owner:usir.test', 'Owner', CommunityRole.owner),
  _member('h-me', _me, 'Me', CommunityRole.admin),
  _member('h-ann', '@ann:usir.test', 'Ann', CommunityRole.member),
  _member('h-zed', '@zed:usir.test', 'Zed', CommunityRole.member),
];

const _bobApplies = JoinApplication(
  userId: _bob,
  displayName: 'Bob',
  answer: '想一起读书',
  appliedAtMs: _now - 2000,
);

const _carolApplies = JoinApplication(
  userId: _carol,
  displayName: 'Carol',
  appliedAtMs: _now - 1000,
);

WaitingMember _waits(
  String user,
  String name, {
  bool here = false,
  List<String> channels = const ['files', 'general'],
}) => WaitingMember(
  userId: user,
  displayName: name,
  sinceMs: _now - 3600000,
  channels: channels,
  continuedHere: here,
  identityChanged: false,
);

/// Approves [user]'s application and waits until the invitations are out.
Future<InviteBatch> _approve(MockCommunity community, String user) async {
  final task = await community.approveApplication(userId: user);
  return (await task.wait()).single;
}

/// Completes the invitations of [users] and waits until they are out.
Future<List<InviteBatch>> _complete(
  MockCommunity community,
  List<String> users,
) async {
  final task = await community.completeInvites(userIds: users);
  return task.wait();
}

/// How far a task is, as a test writes it: `1/4 channels`.
String _progress(TaskProgress p) => '${p.done}/${p.total} ${p.stage}';

final _isCancelled = throwsA(
  isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.cancelled),
);

/// Applies a batch of the member list to [list] as the app does.
void _applyMembers(List<MemberEntry> list, List<MemberListDiff> batch) {
  for (final diff in batch) {
    switch (diff) {
      case MemberListDiff_Reset(:final items):
        list
          ..clear()
          ..addAll(items);
      case MemberListDiff_Insert(:final index, :final item):
        list.insert(index, item);
      case MemberListDiff_Update(:final index, :final item):
        list[index] = item;
      case MemberListDiff_Remove(:final index):
        list.removeAt(index);
    }
  }
}

/// Applies a batch of the application list to [list] as the app does.
void _applyApplications(
  List<JoinApplication> list,
  List<ApplicationListDiff> batch,
) {
  for (final diff in batch) {
    switch (diff) {
      case ApplicationListDiff_Reset(:final items):
        list
          ..clear()
          ..addAll(items);
      case ApplicationListDiff_Insert(:final index, :final item):
        list.insert(index, item);
      case ApplicationListDiff_Update(:final index, :final item):
        list[index] = item;
      case ApplicationListDiff_Remove(:final index):
        list.removeAt(index);
    }
  }
}

/// What a listener of a stream got so far.
class _Seen<T> {
  _Seen(Stream<T> stream) {
    _subscription = stream.listen(events.add);
  }

  final events = <T>[];
  late final StreamSubscription<T> _subscription;

  Future<void> cancel() => _subscription.cancel();
}

int _waitingHint(CommunityView view) => [
  for (final hint in view.hints)
    if (hint is CommunityHint_MembersWaiting) hint.count,
].fold(0, (a, b) => a + b);

void main() {
  setUpAll(installThrowingCore);

  test('the view gives the current one first, then every change', () async {
    final community = MockCommunity(_view(CommunityRole.member));
    final seen = _Seen(community.view());
    await pumpEventQueue();
    expect(seen.events.single.name, '读书会');

    community.current = MockCommunity.copyView(community.current, unread: 3);
    await pumpEventQueue();
    expect(seen.events.map((v) => v.unread), [0, 3]);
    expect((await community.view().first).unread, 3);
    await seen.cancel();
  });

  test('ordinary members get handles, not account IDs', () async {
    final asMember = MockCommunity(
      _view(CommunityRole.member),
      members: _members,
    );
    final batch = await asMember.members().first;
    final items = (batch.single as MemberListDiff_Reset).items;
    expect(items.map((m) => m.handle), ['h-owner', 'h-me', 'h-ann', 'h-zed']);
    expect(items.every((m) => m.userId == null), isTrue);
    expect(items.first.displayName, 'Owner');
    // The user's own entry is marked, without the account.
    expect([for (final m in items) m.isMe], [false, true, false, false]);

    final asAdmin = MockCommunity(
      _view(CommunityRole.admin),
      members: _members,
    );
    final admin =
        (await asAdmin.members().first).single as MemberListDiff_Reset;
    expect(admin.items.map((m) => m.userId), contains('@ann:usir.test'));
    expect([for (final m in admin.items) m.isMe], [false, true, false, false]);
  });

  test('later changes of the member list show no account IDs either', () async {
    final asMember = MockCommunity(
      _view(CommunityRole.member),
      members: _members,
    );
    final seen = _Seen(asMember.members());
    final local = <MemberEntry>[];
    final rebuilt = asMember.members().listen((b) => _applyMembers(local, b));
    await pumpEventQueue();

    final bob = asMember.memberJoined(_bob, name: 'Bob');
    asMember.updateMember(
      MemberEntry(
        handle: 'h-zed',
        userId: '@zed:usir.test',
        isMe: false,
        invited: false,
        displayName: 'Zed',
        role: CommunityRole.member,
        mutedUntilMs: _now + 60000,
        actions: const [],
      ),
    );
    await pumpEventQueue();
    final insert = seen.events[1].single as MemberListDiff_Insert;
    // Between Ann and Zed by nickname.
    expect(insert.index, 3);
    expect(insert.item.handle, bob);
    expect(insert.item.userId, isNull);
    expect(insert.item.isMe, isFalse);
    // An ordinary member may do nothing to another.
    expect(insert.item.actions, isEmpty);
    final update = seen.events[2].single as MemberListDiff_Update;
    expect(update.item.handle, 'h-zed');
    expect(update.item.userId, isNull);
    expect(update.item.mutedUntilMs, _now + 60000);

    // A new nickname moves the entry: a removal and an insertion.
    asMember.updateMember(
      MemberEntry(
        handle: 'h-ann',
        userId: '@ann:usir.test',
        isMe: false,
        invited: false,
        displayName: 'Zoe',
        role: CommunityRole.member,
        actions: const [],
      ),
    );
    asMember.memberLeft(bob);
    await pumpEventQueue();
    final moved = seen.events[3];
    expect(moved, hasLength(2));
    expect((moved.last as MemberListDiff_Insert).item.userId, isNull);
    expect(local.map((m) => m.handle), ['h-owner', 'h-me', 'h-zed', 'h-ann']);
    expect(local.every((m) => m.userId == null), isTrue);
    expect(
      () => asMember.memberLeft(bob),
      throwsA(
        isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.notFound),
      ),
    );

    // The owner and admins see the accounts in the changes too.
    final asAdmin = MockCommunity(
      _view(CommunityRole.admin),
      members: _members,
    );
    final admin = _Seen(asAdmin.members());
    await pumpEventQueue();
    asAdmin.memberJoined(_carol, name: 'Carol');
    await pumpEventQueue();
    final added = admin.events.last.single as MemberListDiff_Insert;
    expect(added.item.userId, _carol);
    expect(added.item.actions, contains(MemberAction.remove));
    await seen.cancel();
    await rebuilt.cancel();
    await admin.cancel();
  });

  test('a nickname takes the place of the global name until it goes', () async {
    final community = MockCommunity(
      _view(CommunityRole.member),
      members: _members,
    );
    final views = _Seen(community.view());
    final local = <MemberEntry>[];
    final rebuilt = community.members().listen((b) => _applyMembers(local, b));
    await pumpEventQueue();
    expect(views.events.single.nickname, isNull);

    for (final (given, nickname, shown) in [
      (' 小雨 ', '小雨', '小雨'),
      ('小雪', '小雪', '小雪'),
      (null, null, 'Me'),
    ]) {
      await community.setNickname(nickname: given);
      await pumpEventQueue();
      expect(views.events.last.nickname, nickname, reason: '$given');
      expect(local.singleWhere((m) => m.isMe).displayName, shown);
      expect(
        [
          for (final m in local)
            if (!m.isMe) m.displayName,
        ],
        ['Owner', 'Ann', 'Zed'],
      );
    }
    await views.cancel();
    await rebuilt.cancel();
  });

  test('a nickname has bounds and is for members', () async {
    final community = MockCommunity(
      _view(CommunityRole.member),
      members: _members,
    );
    // Characters count, not the units they are made of.
    final longest = '😀' * MockCommunity.maxNameLength;
    await community.setNickname(nickname: longest);
    final isInvalid = _throwsUsir(
      'USIR_CLIENT_INVALID_INPUT',
      ErrorKind.invalidInput,
    );
    for (final bad in ['', ' ', '$longest!']) {
      await expectLater(community.setNickname(nickname: bad), isInvalid);
    }
    community.changeError = MockCommunityErrors.limitExceeded;
    await expectLater(
      community.setNickname(),
      _throwsUsir('USIR_COMMUNITY_LIMIT_EXCEEDED', ErrorKind.forbidden),
    );
    community.changeError = null;
    community.out(const CommunityState.left());
    await expectLater(
      community.setNickname(),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );
    expect(community.current.nickname, longest);
    expect(
      community.memberList.singleWhere((m) => m.userId == _me).displayName,
      longest,
    );
  });

  test(
    'a picture in the community takes the place of the global one',
    () async {
      const global = 'mxc://usir.test/global';
      final community = MockCommunity(
        _view(CommunityRole.member),
        members: [
          for (final member in _members)
            member.userId == _me
                ? MockCommunity.copyMember(member, avatar: () => global)
                : member,
        ],
      );
      String? shown() =>
          community.memberList.singleWhere((m) => m.userId == _me).avatar;
      expect(community.current.ownAvatar, isNull);

      await community.setAvatar(path: '/first.jpg');
      final first = community.current.ownAvatar;
      expect(first, startsWith('mxc://usir.test/'));
      expect(shown(), first);
      await community.setAvatar(path: '/second.jpg');
      expect(community.current.ownAvatar, isNot(first));
      expect(shown(), community.current.ownAvatar);
      await community.setAvatar();
      expect(community.current.ownAvatar, isNull);
      expect(shown(), global);
      // The name has nothing to do with it.
      expect(community.current.nickname, isNull);

      await community.setAvatar(path: '/first.jpg');
      final kept = community.current.ownAvatar;
      community.unsupportedPictures.add('/notes.txt');
      await expectLater(
        community.setAvatar(path: '/notes.txt'),
        _throwsUsir(
          'USIR_COMMUNITY_PICTURE_UNSUPPORTED',
          ErrorKind.invalidInput,
        ),
      );
      community.changeError = MockCommunityErrors.noFileSpace(
        scope: 'community',
        limitBytes: 100,
        usedBytes: 100,
      );
      await expectLater(
        community.setAvatar(path: '/second.jpg'),
        _throwsUsir('USIR_MEDIA_QUOTA_EXCEEDED', ErrorKind.forbidden),
      );
      community.changeError = null;
      community.out(const CommunityState.left());
      await expectLater(
        community.setAvatar(),
        _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
      );
      expect(community.current.ownAvatar, kept);
      expect(shown(), kept);
    },
  );

  test('those invited come after the members until they join', () async {
    final asMember = MockCommunity(
      _view(CommunityRole.member),
      members: _members,
    );
    final local = <MemberEntry>[];
    final rebuilt = asMember.members().listen((b) => _applyMembers(local, b));
    final bob = asMember.memberInvited(_bob, name: 'Bob');
    final carol = asMember.memberInvited(_carol);
    asMember.memberJoined('@amy:usir.test', name: 'Amy');
    await pumpEventQueue();
    // Carol has no nickname, which sorts first.
    expect(local.map((m) => m.displayName), [
      'Owner',
      'Me',
      'Amy',
      'Ann',
      'Zed',
      null,
      'Bob',
    ]);
    expect(local.map((m) => m.invited), [...List.filled(5, false), true, true]);
    expect(local.every((m) => m.userId == null && m.actions.isEmpty), isTrue);

    // Bob joins: the same handle and nickname, between Ann and Zed.
    expect(asMember.memberJoined(_bob), bob);
    asMember.memberLeft(carol);
    await pumpEventQueue();
    expect(local.map((m) => m.handle).toList().sublist(3), [
      'h-ann',
      bob,
      'h-zed',
    ]);
    expect(local.map((m) => m.invited), everyElement(isFalse));
    expect(local[4].displayName, 'Bob');
    await rebuilt.cancel();
  });

  test('an approved applicant may take a while to accept', () async {
    final community = MockCommunity(
      _view(CommunityRole.owner, applications: 1),
      members: _members,
      applications: [_bobApplies],
    )..approvedAccept = false;
    await _approve(community, _bob);
    MemberEntry entry() =>
        community.memberList.singleWhere((m) => m.userId == _bob);
    expect(entry().invited, isTrue);
    expect(entry().displayName, 'Bob');
    // Take the invitation back, or ban.
    expect(entry().actions, [MemberAction.remove, MemberAction.ban]);
    community.memberJoined(_bob);
    expect(entry().invited, isFalse);
    expect(entry().actions, contains(MemberAction.makeAdmin));
  });

  test('applications are only for those who review them', () async {
    final asMember = MockCommunity(
      _view(CommunityRole.member, applications: 1),
      applications: [_bobApplies],
    );
    final none = (await asMember.applications().first).single;
    expect((none as ApplicationListDiff_Reset).items, isEmpty);
    await expectLater(
      _approve(asMember, _bob),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );
    await expectLater(
      asMember.rejectApplication(userId: _bob),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );
    expect(asMember.applicationList, hasLength(1));

    final asAdmin = MockCommunity(
      _view(CommunityRole.admin, applications: 2),
      applications: [_bobApplies, _carolApplies],
    );
    final all = (await asAdmin.applications().first).single;
    final items = (all as ApplicationListDiff_Reset).items;
    expect(items.map((a) => a.userId), [_bob, _carol]);
    expect(items.first.answer, '想一起读书');

    // An open community takes no applications.
    final open = MockCommunity(_view(CommunityRole.owner, mode: JoinMode.open));
    final empty = (await open.applications().first).single;
    expect((empty as ApplicationListDiff_Reset).items, isEmpty);
  });

  test(
    'applications arrive and are withdrawn while the list is open',
    () async {
      final community = MockCommunity(
        _view(CommunityRole.admin, applications: 1),
        applications: [_bobApplies],
      );
      final local = <JoinApplication>[];
      final subscription = community.applications().listen(
        (b) => _applyApplications(local, b),
      );
      community.receiveApplication(_carolApplies);
      await pumpEventQueue();
      expect(local.map((a) => a.userId), [_bob, _carol]);
      expect(community.current.applications, 2);

      community.withdrawApplication(_bob);
      await pumpEventQueue();
      expect(local.map((a) => a.userId), [_carol]);
      expect(community.current.applications, 1);
      await subscription.cancel();

      // An ordinary member's view does not count them.
      final asMember = MockCommunity(_view(CommunityRole.member));
      asMember.receiveApplication(_bobApplies);
      expect(asMember.current.applications, 0);
      expect(
        ((await asMember.applications().first).single
                as ApplicationListDiff_Reset)
            .items,
        isEmpty,
      );
    },
  );

  test(
    'approving invites into every channel, announcements and files first',
    () async {
      // Dan waits for invitations another device started.
      final dan = _waits(_dan, 'Dan');
      final community = MockCommunity(
        _view(CommunityRole.admin, applications: 2),
        members: _members,
        applications: [_bobApplies, _carolApplies],
        waiting: [dan],
      );
      final applications = _Seen(community.applications());
      final members = _Seen(community.members());
      final waiting = _Seen(community.waiting());

      final batch = await _approve(community, _bob);
      expect(batch.userId, _bob);
      // The channel without a room gets no invitation.
      expect(batch.invited, ['announcements', 'files', 'general']);
      expect(batch.stopped, isNull);
      await pumpEventQueue();

      expect(applications.events.last, [
        const ApplicationListDiff.remove(index: 0),
      ]);
      final insert = members.events.last.single as MemberListDiff_Insert;
      // After the owner and the admin, between Ann and Zed by nickname.
      expect(insert.index, 3);
      expect(insert.item.userId, _bob);
      expect(insert.item.displayName, 'Bob');
      expect(insert.item.role, CommunityRole.member);
      // An admin may remove, ban and mute a member, not make it an admin.
      expect(insert.item.actions, [
        MemberAction.remove,
        MemberAction.ban,
        MemberAction.mute,
        MemberAction.unmute,
      ]);
      expect(community.current.applications, 1);
      // Approving completes nobody else.
      expect(community.waitingList, [dan]);
      expect(waiting.events, hasLength(1));
      expect(_waitingHint(community.current), 1);

      // The application is gone now.
      await expectLater(
        _approve(community, _bob),
        _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
      );
      await applications.cancel();
      await members.cancel();
      await waiting.cancel();
    },
  );

  test('a batch that stops leaves the rest to this device', () async {
    final dan = _waits(_dan, 'Dan');
    final community = MockCommunity(
      _view(CommunityRole.owner, applications: 1),
      applications: [_bobApplies],
      waiting: [dan],
      clock: () => _now,
    )..stopInvitesAt = ('files', MockCommunityErrors.budgetSpent);
    final waiting = _Seen(community.waiting());

    final batch = await _approve(community, _bob);
    expect(batch.invited, ['announcements']);
    expect(batch.stopped?.channel, 'files');
    expect(batch.stopped?.error.code, 'M_TOO_LARGE');
    await pumpEventQueue();

    final insert = waiting.events.last.single as WaitingListDiff_Insert;
    expect(insert.index, 1);
    final entry = insert.item;
    expect(entry.userId, _bob);
    expect(entry.channels, ['files', 'general']);
    expect(entry.continuedHere, isTrue);
    expect(entry.sinceMs, _now);
    expect(_waitingHint(community.current), 2);
    expect(community.current.applications, 0);
    // The member another device approved still waits for an admin.
    expect(community.waitingList.first, dan);
    await waiting.cancel();
  });

  test(
    'what another device started is completed only when an admin asks',
    () async {
      final community = MockCommunity(
        _view(CommunityRole.admin),
        waiting: [
          _waits(_bob, 'Bob'),
          _waits(_carol, 'Carol'),
          _waits(_me, 'Me'),
        ],
      );
      final waiting = _Seen(community.waiting());
      // Nothing happens on its own.
      await pumpEventQueue();
      await Future<void>.delayed(const Duration(milliseconds: 10));
      expect(community.waitingList, hasLength(3));
      expect(waiting.events, hasLength(1));
      // The list and the count leave the user out.
      final first = waiting.events.single.single as WaitingListDiff_Reset;
      expect(first.items.map((w) => w.userId), [_bob, _carol]);
      expect(_waitingHint(community.current), 2);

      final done = await _complete(community, [_bob, '@nobody:usir.test']);
      expect(done.map((b) => b.userId), [_bob]);
      expect(done.single.invited, ['files', 'general']);
      expect(community.waitingList.map((w) => w.userId), [_carol, _me]);
      await pumpEventQueue();
      expect(waiting.events.last, [const WaitingListDiff.remove(index: 0)]);

      // Again: Bob is not on the list any more, so nothing goes out twice.
      expect(await _complete(community, [_bob]), isEmpty);
      // The user's own entry is not completed by the user.
      expect(await _complete(community, [_me]), isEmpty);
      expect(community.waitingList.map((w) => w.userId), [_carol, _me]);
      expect(_waitingHint(community.current), 1);

      // The reconciler lists more: shown, unless it is the user.
      community.addWaiting(_waits(_dan, 'Dan'));
      community.addWaiting(_waits(_me, 'Me again'));
      await pumpEventQueue();
      expect(waiting.events.last, [
        WaitingListDiff.insert(index: 1, item: _waits(_dan, 'Dan')),
      ]);
      expect(_waitingHint(community.current), 2);
      expect(community.waitingList, hasLength(4));
      await waiting.cancel();
    },
  );

  test('completing stops after a batch that stops everyone', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin),
      waiting: [_waits(_bob, 'Bob'), _waits(_carol, 'Carol')],
    );
    // Counted from the start.
    expect(_waitingHint(community.current), 2);
    community.stopInvitesAt = ('general', MockCommunityErrors.budgetSpent);
    final done = await _complete(community, [_bob, _carol]);
    expect(done, hasLength(1));
    expect(done.single.invited, ['files']);
    expect(done.single.stopped?.channel, 'general');

    // This device goes on with Bob from now on; Carol waits as before.
    final bob = community.waitingList.first;
    expect(bob.channels, ['general']);
    expect(bob.continuedHere, isTrue);
    expect(community.waitingList.last.continuedHere, isFalse);
    expect(_waitingHint(community.current), 2);
  });

  test('completing goes on after a stop that is the member\'s own', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin),
      waiting: [
        _waits(_bob, 'Bob'),
        _waits(_dan, 'Dan', channels: const []),
        _waits(_carol, 'Carol'),
      ],
    );
    final view = _Seen(community.view());
    // Bob is banned from the chat channel, say: that stops Bob only.
    community.stopInvitesAt = ('general', MockCommunityErrors.forbidden);
    final done = await _complete(community, [_bob, _dan, _carol]);
    // Dan has nothing left to send and is skipped.
    expect(done.map((b) => b.userId), [_bob, _carol]);
    expect(done.every((b) => b.stopped?.channel == 'general'), isTrue);
    expect(community.waitingList.map((w) => w.continuedHere), [
      true,
      false,
      true,
    ]);

    // Nothing to do: the view stays as it was.
    await pumpEventQueue();
    final count = view.events.length;
    expect(await _complete(community, [_dan]), isEmpty);
    await pumpEventQueue();
    expect(view.events, hasLength(count));
    await view.cancel();
  });

  test('ordinary members do not complete or see the waiting list', () async {
    final community = MockCommunity(
      _view(CommunityRole.member),
      waiting: [_waits(_bob, 'Bob')],
    );
    final first = (await community.waiting().first).single;
    expect((first as WaitingListDiff_Reset).items, isEmpty);
    await expectLater(
      _complete(community, [_bob]),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );
    expect(community.waitingList, hasLength(1));
    expect(_waitingHint(community.current), 0);

    // An open community has no waiting list either, for its owner too.
    final open = MockCommunity(
      _view(CommunityRole.owner, mode: JoinMode.open),
      waiting: [_waits(_bob, 'Bob')],
    );
    final none = (await open.waiting().first).single;
    expect((none as WaitingListDiff_Reset).items, isEmpty);
    expect(_waitingHint(open.current), 0);
  });

  test('an approval tells how far it is', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin, applications: 1),
      applications: [_bobApplies],
    )..holdInvites = true;
    final task = await community.approveApplication(userId: _bob);
    final control = community.inviteTasks.single;
    expect(control, same(task));
    final seen = _Seen(task.progress());
    await pumpEventQueue();
    // The invitation into the community and into three channels.
    expect(seen.events.map(_progress), ['0/4 space']);
    expect(community.applicationList, hasLength(1));

    control.sendNext();
    await pumpEventQueue();
    // In the community now, and no application any more.
    expect(community.applicationList, isEmpty);
    expect(community.memberList.map((m) => m.userId), [_bob]);
    control.rateLimit();
    control.sendNext();
    await pumpEventQueue();
    control.sendAll();
    final batch = (await task.wait()).single;
    expect(batch.invited, ['announcements', 'files', 'general']);
    expect(seen.events.map(_progress), [
      '0/4 space',
      '1/4 space',
      '1/4 channels',
      '1/4 rate_limited',
      '1/4 channels',
      '2/4 channels',
      '3/4 channels',
      '4/4 channels',
    ]);
    // Once it has ended a listener gets the last progress, and waiting and
    // cancelling again change nothing.
    expect((await task.progress().toList()).map(_progress), ['4/4 channels']);
    await task.cancel();
    expect((await task.wait()).single, batch);
    expect(community.waitingList, isEmpty);
    await seen.cancel();
  });

  test('a cancelled approval changes nothing before the invitation', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin, applications: 1),
      members: _members,
      applications: [_bobApplies],
    )..holdInvites = true;
    final task = await community.approveApplication(userId: _bob);
    await pumpEventQueue();
    await task.cancel();
    await expectLater(task.wait(), _isCancelled);
    expect(community.applicationList, [_bobApplies]);
    expect(community.current.applications, 1);
    expect(community.memberList, hasLength(_members.length));
    expect(community.waitingList, isEmpty);

    // The application can still be approved.
    community.holdInvites = false;
    expect((await _approve(community, _bob)).invited, hasLength(3));
  });

  test('a cancelled approval leaves the rest to an admin', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin, applications: 1),
      applications: [_bobApplies],
      clock: () => _now,
    )..holdInvites = true;
    final task = await community.approveApplication(userId: _bob);
    final control = community.inviteTasks.single;
    await pumpEventQueue();
    for (var sent = 0; sent < 2; sent++) {
      control.sendNext();
      await pumpEventQueue();
    }
    await task.cancel();
    await expectLater(task.wait(), _isCancelled);
    expect(control.ended, isTrue);

    // In the community, with the announcements; this device does not go on
    // by itself with what is left.
    expect(community.applicationList, isEmpty);
    final entry = community.waitingList.single;
    expect(entry.userId, _bob);
    expect(entry.channels, ['files', 'general']);
    expect(entry.sinceMs, _now);
    expect(entry.continuedHere, isFalse);
    expect(_waitingHint(community.current), 1);

    community.holdInvites = false;
    final done = await _complete(community, [_bob]);
    expect(done.single.invited, ['files', 'general']);
    expect(community.waitingList, isEmpty);
  });

  test('completing several members counts them together', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin),
      waiting: [
        _waits(_bob, 'Bob', channels: const ['general']),
        _waits(_carol, 'Carol'),
        _waits(_dan, 'Dan'),
      ],
    )..holdInvites = true;
    final task = await community.completeInvites(userIds: [_dan, _carol, _bob]);
    final control = community.inviteTasks.single;
    final seen = _Seen(task.progress());
    await pumpEventQueue();
    for (var sent = 0; sent < 2; sent++) {
      control.sendNext();
      await pumpEventQueue();
    }
    await task.cancel();
    await expectLater(task.wait(), _isCancelled);
    expect(seen.events.map(_progress), [
      '0/5 channels',
      '1/5 channels',
      '2/5 channels',
    ]);
    // Bob is complete, Carol was next and waits for an admin again, Dan
    // stays as he was.
    final [carol, dan] = community.waitingList;
    expect((carol.userId, carol.continuedHere), (_carol, false));
    expect(carol.channels, ['general']);
    expect((dan.userId, dan.channels), (_dan, _waits(_dan, 'Dan').channels));
    await seen.cancel();
  });

  test('one task runs at a time', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin, applications: 2),
      applications: [_bobApplies, _carolApplies],
    )..holdInvites = true;
    final first = await community.approveApplication(userId: _bob);
    final second = await community.approveApplication(userId: _carol);
    final third = await community.approveApplication(userId: _carol);
    final waiting = _Seen(second.progress());
    await pumpEventQueue();
    expect(waiting.events, isEmpty);

    // Cancelled while it waits for its turn: nothing happens.
    await second.cancel();
    await expectLater(second.wait(), _isCancelled);
    expect(waiting.events, isEmpty);
    expect(community.applicationList, hasLength(2));

    final [bob, _, carol] = community.inviteTasks;
    expect(() => carol.sendNext(), throwsStateError);
    bob.sendAll();
    expect((await first.wait()).single.userId, _bob);
    await pumpEventQueue();
    expect(carol.ended, isFalse);
    carol.sendAll();
    expect((await third.wait()).single.userId, _carol);
    expect(community.applicationList, isEmpty);
    await waiting.cancel();
  });

  test('a full community leaves the application waiting', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin, applications: 1),
      applications: [_bobApplies],
    )..approvalError = MockCommunityErrors.limitExceeded;
    await expectLater(
      _approve(community, _bob),
      throwsA(MockCommunityErrors.limitExceeded),
    );
    expect(community.applicationList, [_bobApplies]);
    expect(community.current.applications, 1);
    expect(community.waitingList, isEmpty);

    community.approvalError = null;
    final batch = await _approve(community, _bob);
    expect(batch.stopped, isNull);
    expect(community.applicationList, isEmpty);
  });

  test('an application withdrawn meanwhile is not approved', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin, applications: 1),
      members: _members,
      applications: [_bobApplies],
    )..holdInvites = true;
    final task = await community.approveApplication(userId: _bob);
    await pumpEventQueue();
    community.withdrawApplication(_bob);
    community.inviteTasks.single.sendAll();
    await expectLater(
      task.wait(),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    expect(community.memberList, hasLength(_members.length));
    expect(community.waitingList, isEmpty);
  });

  test('rejecting an application, and again', () async {
    final dan = _waits(_dan, 'Dan');
    final community = MockCommunity(
      _view(CommunityRole.owner, applications: 2),
      applications: [_bobApplies, _carolApplies],
      waiting: [dan],
    );
    final seen = _Seen(community.applications());
    final waiting = _Seen(community.waiting());
    await community.rejectApplication(userId: _carol, reason: '名额满了');
    await pumpEventQueue();
    expect(seen.events.last, [const ApplicationListDiff.remove(index: 1)]);
    expect(community.applicationList.map((a) => a.userId), [_bob]);
    expect(community.current.applications, 1);
    await expectLater(
      community.rejectApplication(userId: _carol),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    // Rejecting completes nobody either.
    expect(community.waitingList, [dan]);
    expect(waiting.events, hasLength(1));
    await seen.cancel();
    await waiting.cancel();
  });

  test('the actions follow the table of roles', () {
    final owner = MockCommunity.actionsFor(
      CommunityRole.owner,
      JoinMode.invite,
    );
    expect(owner, contains(CommunityAction.dissolve));
    expect(owner, isNot(contains(CommunityAction.leave)));
    // Invite-only communities are not listed, and take no applications.
    expect(owner, isNot(contains(CommunityAction.editListing)));
    expect(owner, isNot(contains(CommunityAction.reviewApplications)));
    final admin = MockCommunity.actionsFor(
      CommunityRole.admin,
      JoinMode.approval,
    );
    expect(
      admin,
      containsAll([
        CommunityAction.reviewApplications,
        CommunityAction.completeInvites,
        CommunityAction.leave,
      ]),
    );
    expect(admin, isNot(contains(CommunityAction.manageAdmins)));
    final member = MockCommunity.actionsFor(
      CommunityRole.member,
      JoinMode.open,
    );
    expect(member, [
      CommunityAction.uploadFile,
      CommunityAction.postInChat,
      CommunityAction.setCommunityProfile,
      CommunityAction.report,
      CommunityAction.leave,
    ]);
    expect(
      MockCommunity.memberActions(
        CommunityRole.owner,
        CommunityRole.admin,
        sameServer: true,
      ),
      [
        MemberAction.remove,
        MemberAction.ban,
        MemberAction.revokeAdmin,
        MemberAction.transferTo,
      ],
    );
    // Ownership goes only to a member on the community's server.
    expect(
      MockCommunity.memberActions(
        CommunityRole.owner,
        CommunityRole.member,
        sameServer: false,
      ),
      isNot(contains(MemberAction.transferTo)),
    );
    // Admins cannot touch the owner or each other.
    expect(
      MockCommunity.memberActions(
        CommunityRole.admin,
        CommunityRole.admin,
        sameServer: true,
      ),
      isEmpty,
    );
    // An invitation can be taken back by those who could remove a member.
    for (final (viewer, actions) in [
      (CommunityRole.owner, [MemberAction.remove, MemberAction.ban]),
      (CommunityRole.admin, [MemberAction.remove, MemberAction.ban]),
      (CommunityRole.member, isEmpty),
    ]) {
      expect(
        MockCommunity.memberActions(
          viewer,
          CommunityRole.member,
          sameServer: true,
          invited: true,
        ),
        actions,
      );
    }
  });

  test('the channels share the notifications of the community', () async {
    final community = MockCommunity(
      _view(CommunityRole.member, mode: JoinMode.open),
    );
    Future<MockConversation> open(String key) async =>
        await community.openChannel(key: key) as MockConversation;
    // Everything notifies until the user changes that.
    expect(
      community.current.mute,
      const MuteState(muted: false, mentions: true),
    );
    final general = await open('general');
    final views = _Seen(community.view());
    await community.setMuted(muted: true);
    final files = await open('files');
    // What the user sets in a channel goes for the others as well.
    await files.setMentionAlerts(enabled: false);
    await pumpEventQueue();
    List<MuteState?> all() => [
      community.current.mute,
      general.current.mute,
      files.current.mute,
    ];
    expect(all(), everyElement(const MuteState(muted: true, mentions: false)));
    expect(views.events.last.mute, community.current.mute);

    // The last change stands, however soon it follows the one before.
    final changes = [
      general.setMuted(muted: false),
      community.setMentionAlerts(enabled: true),
      community.setMuted(muted: true),
    ];
    await Future.wait(changes);
    await pumpEventQueue();
    expect(all(), everyElement(const MuteState(muted: true, mentions: true)));

    // Each of the two leaves the other as it is.
    await community.setMentionAlerts(enabled: false);
    expect(all(), everyElement(const MuteState(muted: true, mentions: false)));
    await community.setMuted(muted: false);
    expect(all(), everyElement(const MuteState(muted: false, mentions: false)));

    // Who has a channel open does not hear of what does not concern it.
    final states = _Seen(general.state());
    community.current = MockCommunity.copyView(community.current, unread: 3);
    await pumpEventQueue();
    expect(states.events, hasLength(1));
    await states.cancel();
    await views.cancel();
  });

  test('in an encrypted community mentions are no choice', () async {
    final community = MockCommunity(_view(CommunityRole.member));
    final isForbidden = _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden);
    expect(community.current.mute, const MuteState(muted: false));
    await community.setMuted(muted: true);
    expect(community.current.mute, const MuteState(muted: true));
    await expectLater(
      community.setMentionAlerts(enabled: true),
      _throwsUsir('USIR_CLIENT_UNSUPPORTED', ErrorKind.unsupported),
    );
    final general = await community.openChannel(key: 'general');
    community.out(const CommunityState.left());
    expect(community.current.mute, isNull);
    final views = _Seen(community.view());
    await expectLater(community.setMuted(muted: false), isForbidden);
    await expectLater(community.setMentionAlerts(enabled: true), isForbidden);
    // Not a member, so nothing a channel says counts either.
    await general.setMuted(muted: false);
    await pumpEventQueue();
    expect(community.current.mute, isNull);
    expect(views.events, hasLength(1));
    await views.cancel();
  });

  test('an open community that becomes encrypted asks no more', () async {
    final community = MockCommunity(
      _view(CommunityRole.owner, mode: JoinMode.open),
    );
    final general =
        await community.openChannel(key: 'general') as MockConversation;
    await community.setMuted(muted: true);
    await community.change(
      change: const CommunityChange.joinMode(joinMode: JoinMode.approval),
    );
    for (final mute in [community.current.mute, general.current.mute]) {
      expect(mute, const MuteState(muted: true));
    }
  });

  test('channels open by key once their room exists', () async {
    final community = MockCommunity(_view(CommunityRole.member));
    final general = await community.openChannel(key: 'general');
    expect(await community.openChannel(key: 'general'), same(general));
    expect(community.channels['general'], same(general));
    await expectLater(
      community.openChannel(key: 'later'),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await expectLater(
      community.openChannel(key: 'nope'),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
  });
}
