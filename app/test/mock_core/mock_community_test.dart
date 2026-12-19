// SPDX-License-Identifier: AGPL-3.0-only

// The mock of Community behaves as core/usir-ffi/src/api/community.rs
// documents: streams give the current value first, ordinary members get
// handles without account IDs, approving invites into every channel in
// order, and the waiting list is completed only when an admin asks.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

const _me = '@me:usir.test';
const _bob = '@bob:hs2.usir.test';
const _carol = '@carol:usir.test';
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

WaitingMember _waits(String user, String name, {bool here = false}) =>
    WaitingMember(
      userId: user,
      displayName: name,
      sinceMs: _now - 3600000,
      channels: const ['files', 'general'],
      continuedHere: here,
    );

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

    final asAdmin = MockCommunity(
      _view(CommunityRole.admin),
      members: _members,
    );
    final admin =
        (await asAdmin.members().first).single as MemberListDiff_Reset;
    expect(admin.items.map((m) => m.userId), contains('@ann:usir.test'));
  });

  test('applications are only for those who review them', () async {
    final asMember = MockCommunity(
      _view(CommunityRole.member, applications: 1),
      applications: [_bobApplies],
    );
    final none = (await asMember.applications().first).single;
    expect((none as ApplicationListDiff_Reset).items, isEmpty);
    await expectLater(
      asMember.approveApplication(userId: _bob),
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
    'approving invites into every channel, announcements and files first',
    () async {
      final community = MockCommunity(
        _view(CommunityRole.admin, applications: 2),
        members: _members,
        applications: [_bobApplies, _carolApplies],
      );
      final applications = _Seen(community.applications());
      final members = _Seen(community.members());

      final batch = await community.approveApplication(userId: _bob);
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
      expect(community.waitingList, isEmpty);

      // The application is gone now.
      await expectLater(
        community.approveApplication(userId: _bob),
        _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
      );
      await applications.cancel();
      await members.cancel();
    },
  );

  test('a batch that stops leaves the rest to this device', () async {
    final community = MockCommunity(
      _view(CommunityRole.owner, applications: 1),
      applications: [_bobApplies],
      clock: () => _now,
    )..stopInvitesAt = ('files', MockCommunityErrors.budgetSpent);
    final waiting = _Seen(community.waiting());

    final batch = await community.approveApplication(userId: _bob);
    expect(batch.invited, ['announcements']);
    expect(batch.stopped?.channel, 'files');
    expect(batch.stopped?.error.code, 'M_TOO_LARGE');
    await pumpEventQueue();

    final entry = (waiting.events.last.single as WaitingListDiff_Insert).item;
    expect(entry.userId, _bob);
    expect(entry.channels, ['files', 'general']);
    expect(entry.continuedHere, isTrue);
    expect(entry.sinceMs, _now);
    expect(_waitingHint(community.current), 1);
    expect(community.current.applications, 0);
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

      final done = await community.completeInvites(
        userIds: [_bob, '@nobody:usir.test'],
      );
      expect(done.map((b) => b.userId), [_bob]);
      expect(done.single.invited, ['files', 'general']);
      expect(community.waitingList.map((w) => w.userId), [_carol, _me]);
      await pumpEventQueue();
      expect(waiting.events.last, [const WaitingListDiff.remove(index: 0)]);

      // Again: Bob is not on the list any more, so nothing goes out twice.
      expect(await community.completeInvites(userIds: [_bob]), isEmpty);
      // The user's own entry is not completed by the user.
      expect(await community.completeInvites(userIds: [_me]), isEmpty);
      expect(community.waitingList.map((w) => w.userId), [_carol, _me]);
      await waiting.cancel();
    },
  );

  test('completing stops after the first batch that stopped', () async {
    final community = MockCommunity(
      _view(CommunityRole.admin),
      waiting: [_waits(_bob, 'Bob'), _waits(_carol, 'Carol')],
    );
    expect(_waitingHint(community.current), 0);
    community.stopInvitesAt = ('general', MockCommunityErrors.budgetSpent);
    final done = await community.completeInvites(userIds: [_bob, _carol]);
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

  test('ordinary members do not complete or see the waiting list', () async {
    final community = MockCommunity(
      _view(CommunityRole.member),
      waiting: [_waits(_bob, 'Bob')],
    );
    final first = (await community.waiting().first).single;
    expect((first as WaitingListDiff_Reset).items, isEmpty);
    await expectLater(
      community.completeInvites(userIds: [_bob]),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );
    expect(community.waitingList, hasLength(1));
  });

  test('rejecting an application, and again', () async {
    final community = MockCommunity(
      _view(CommunityRole.owner, applications: 2),
      applications: [_bobApplies, _carolApplies],
    );
    final seen = _Seen(community.applications());
    await community.rejectApplication(userId: _carol, reason: '名额满了');
    await pumpEventQueue();
    expect(seen.events.last, [const ApplicationListDiff.remove(index: 1)]);
    expect(community.applicationList.map((a) => a.userId), [_bob]);
    expect(community.current.applications, 1);
    await expectLater(
      community.rejectApplication(userId: _carol),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await seen.cancel();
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
