// SPDX-License-Identifier: AGPL-3.0-only

// The mock of Community invites accounts and checks who they are as
// core/usir-ffi/src/api/community.rs documents: in an encrypted community
// nothing goes to an account whose encryption identity does not pass, a
// changed one passes once the user confirmed it, and completing goes on
// with the next member.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';

const _me = '@me:usir.test';
const _bob = '@bob:hs2.usir.test';
const _carol = '@carol:usir.test';
const _dan = '@dan:usir.test';
const _now = 1797465600000;

const _changed = MockCommunityErrors.identityChanged;

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

final _throwsChanged = _throwsUsir(
  'USIR_COMMUNITY_IDENTITY_CHANGED',
  ErrorKind.conflict,
);

final _throwsNotFound = _throwsUsir(
  'USIR_CLIENT_NOT_FOUND',
  ErrorKind.notFound,
);

ChannelView _channel(String key, ChannelKind kind, int order) => ChannelView(
  key: key,
  name: key,
  kind: kind,
  order: order,
  roomId: '!$key',
  access: const ChannelAccess.joined(history: HistoryAccess.full()),
  unread: 0,
);

/// The channels in the order invitations go out.
const _inOrder = ['announcements', 'files', 'general'];

CommunityView _view(
  JoinMode mode, {
  CommunityRole role = CommunityRole.owner,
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
  ],
  unread: 0,
  actions: MockCommunity.actionsFor(role, mode),
  applications: applications,
  hints: const [],
);

const _bobApplies = JoinApplication(
  userId: _bob,
  displayName: 'Bob',
  appliedAtMs: _now,
);

WaitingMember _waits(String user) => WaitingMember(
  userId: user,
  sinceMs: _now,
  channels: const ['files', 'general'],
  continuedHere: false,
  identityChanged: false,
);

Future<InviteBatch> _invite(MockCommunity community, String user) async =>
    (await (await community.invite(userId: user)).wait()).single;

Future<InviteBatch> _approve(MockCommunity community, String user) async =>
    (await (await community.approveApplication(userId: user)).wait()).single;

Future<List<InviteBatch>> _complete(
  MockCommunity community,
  List<String> users,
) async => (await community.completeInvites(userIds: users)).wait();

/// Who is in the member list, and whether they are only invited.
Map<String?, bool> _members(MockCommunity community) => {
  for (final m in community.memberList) m.userId: m.invited,
};

void main() {
  test('an invited account joins when it likes', () async {
    final community = MockCommunity(_view(JoinMode.invite), clock: () => _now);
    final task = await community.invite(userId: _bob);
    final progress = await task
        .progress()
        .map((p) => '${p.done}/${p.total} ${p.stage}')
        .toList();
    expect(progress.first, '0/4 space');
    expect(progress.last, '4/4 channels');
    expect((await task.wait()).single.invited, _inOrder);
    expect(_members(community), {_bob: true});
    expect(community.waitingList, isEmpty);

    community.memberJoined(_bob, name: 'Bob');
    expect(_members(community), {_bob: false});
    // Nothing was left to send.
    expect(community.waitingList, isEmpty);
    await expectLater(
      _invite(community, _bob),
      _throwsUsir('USIR_COMMUNITY_ALREADY_MEMBER', ErrorKind.conflict),
    );
  });

  test('what an invitation left open waits once the account joined', () async {
    final community = MockCommunity(_view(JoinMode.invite), clock: () => _now)
      ..stopInvitesAt = ('files', MockCommunityErrors.budgetSpent);
    final batch = await _invite(community, _bob);
    expect(batch.invited, ['announcements']);
    expect(batch.stopped?.channel, 'files');
    // The list has only members.
    expect(community.waitingList, isEmpty);

    // Inviting again sends only what is missing.
    community.stopInvitesAt = ('general', MockCommunityErrors.budgetSpent);
    final again = await community.invite(userId: _bob);
    final last = await again.progress().last;
    expect((last.done, last.total), (BigInt.from(3), BigInt.from(4)));
    expect((await again.wait()).single.invited, ['files']);

    community.memberJoined(_bob, name: 'Bob');
    final waiting = community.waitingList.single;
    expect(waiting.userId, _bob);
    expect(waiting.channels, ['general']);
    expect(waiting.continuedHere, isTrue);
    expect(waiting.identityChanged, isFalse);

    // Taken back before the account joins, nothing waits.
    community.stopInvitesAt = ('files', MockCommunityErrors.budgetSpent);
    await _invite(community, _dan);
    await community.removeMember(userId: _dan);
    community.memberJoined(_dan);
    expect(community.waitingList.map((w) => w.userId), [_bob]);

    // And nothing waits once the rest went out.
    await _invite(community, _carol);
    community.stopInvitesAt = null;
    expect((await _invite(community, _carol)).invited, ['files', 'general']);
    community.memberJoined(_carol);
    expect(community.waitingList.map((w) => w.userId), [_bob]);
  });

  test('inviting an applicant approves the application', () async {
    final community = MockCommunity(
      _view(JoinMode.approval, applications: 1),
      applications: [_bobApplies],
    );
    // Inviting somebody else leaves it open.
    await _invite(community, _carol);
    expect(community.applicationList, hasLength(1));
    expect(community.current.applications, 1);

    expect((await _invite(community, _bob)).invited, _inOrder);
    expect(_members(community), {_carol: true, _bob: false});
    final bob = community.memberList.firstWhere((m) => m.userId == _bob);
    expect(bob.displayName, 'Bob');
    expect(community.applicationList, isEmpty);
    expect(community.current.applications, 0);
  });

  test('only the owner and admins invite', () async {
    final community = MockCommunity(
      _view(JoinMode.approval, role: CommunityRole.member),
    );
    await expectLater(
      _invite(community, _bob),
      _throwsUsir('M_FORBIDDEN', ErrorKind.forbidden),
    );
    expect(community.memberList, isEmpty);
  });

  test('a banned account is invited once the ban is lifted', () async {
    final community = MockCommunity(
      _view(JoinMode.approval),
      banned: const [BannedAccount(userId: _bob)],
    );
    await expectLater(
      _invite(community, _bob),
      _throwsUsir('USIR_COMMUNITY_BANNED', ErrorKind.conflict),
    );
    await community.unban(userId: _bob);
    expect((await _invite(community, _bob)).stopped, isNull);
  });

  test('a full community lets nobody in', () async {
    final community = MockCommunity(
      _view(JoinMode.approval, applications: 1),
      applications: [_bobApplies],
    )..approvalError = MockCommunityErrors.limitExceeded;
    for (final user in [_bob, _carol]) {
      await expectLater(
        _invite(community, user),
        _throwsUsir('USIR_COMMUNITY_LIMIT_EXCEEDED', ErrorKind.forbidden),
      );
    }
    expect(community.memberList, isEmpty);
    expect(community.applicationList, hasLength(1));
    expect(community.current.applications, 1);
  });

  test('an invitation can be cancelled', () async {
    final community = MockCommunity(_view(JoinMode.invite), clock: () => _now)
      ..holdInvites = true;
    await community.invite(userId: _bob);
    final task = community.inviteTasks.single;
    await pumpEventQueue();
    task.sendNext();
    await pumpEventQueue();
    await task.cancel();
    await expectLater(
      task.wait(),
      _throwsUsir('USIR_CLIENT_CANCELLED', ErrorKind.cancelled),
    );
    community.memberJoined(_bob);
    final waiting = community.waitingList.single;
    expect(waiting.channels, _inOrder);
    expect(waiting.continuedHere, isFalse);
    expect(waiting.identityChanged, isFalse);
  });

  test('a changed identity is confirmed before anything goes out', () async {
    final community = MockCommunity(
      _view(JoinMode.approval, applications: 1),
      applications: [_bobApplies],
    );
    community.identityProblems.addAll({_bob: _changed, _carol: _changed});
    // Nothing asked yet.
    await expectLater(community.confirmIdentity(userId: _bob), _throwsNotFound);
    for (final call in [_approve, _invite]) {
      await expectLater(call(community, _bob), _throwsChanged);
    }
    await expectLater(_invite(community, _carol), _throwsChanged);
    expect(community.applicationList, hasLength(1));
    expect(community.memberList, isEmpty);

    // Changed once more since the app asked.
    community.confirmError = _changed;
    await expectLater(community.confirmIdentity(userId: _bob), _throwsChanged);
    await expectLater(community.confirmIdentity(userId: _bob), _throwsNotFound);
    await expectLater(_approve(community, _bob), _throwsChanged);
    // After any other error the question stays.
    community.confirmError = MockCommunityErrors.remoteUnreachable;
    await expectLater(
      community.confirmIdentity(userId: _bob),
      throwsA(MockCommunityErrors.remoteUnreachable),
    );
    community.confirmError = null;
    await community.confirmIdentity(userId: _bob);
    expect((await _approve(community, _bob)).stopped, isNull);
    // One question, one answer: Carol's is still open.
    await expectLater(_invite(community, _carol), _throwsChanged);
  });

  test(
    'an identity with nothing to compare it with is confirmed too',
    () async {
      const noRecord = MockCommunityErrors.identityNoRecord;
      final community = MockCommunity(_view(JoinMode.invite))
        ..identityProblems[_bob] = noRecord;
      await expectLater(
        _invite(community, _bob),
        _throwsUsir('USIR_COMMUNITY_IDENTITY_NO_RECORD', ErrorKind.conflict),
      );
      expect(community.memberList, isEmpty);
      await community.confirmIdentity(userId: _bob);
      expect((await _invite(community, _bob)).invited, _inOrder);
    },
  );

  test('what cannot be confirmed ends with why', () async {
    for (final (error, code, kind) in [
      (
        MockCommunityErrors.identityNotSetUp,
        'USIR_COMMUNITY_IDENTITY_NOT_SET_UP',
        ErrorKind.conflict,
      ),
      (
        MockCommunityErrors.identityUpdating,
        'USIR_COMMUNITY_IDENTITY_UPDATING',
        ErrorKind.unavailable,
      ),
      (
        MockCommunityErrors.identityUnproven,
        'USIR_COMMUNITY_IDENTITY_UNPROVEN',
        ErrorKind.conflict,
      ),
      (
        MockCommunityErrors.identityWarning,
        'USIR_COMMUNITY_IDENTITY_WARNING',
        ErrorKind.conflict,
      ),
    ]) {
      final community = MockCommunity(_view(JoinMode.invite))
        ..identityProblems[_bob] = error;
      await expectLater(_invite(community, _bob), _throwsUsir(code, kind));
      await expectLater(
        community.confirmIdentity(userId: _bob),
        _throwsNotFound,
      );
      expect(community.memberList, isEmpty);
      community.identityProblems.clear();
      expect((await _invite(community, _bob)).invited, _inOrder);
    }
  });

  test('an open community checks nobody', () async {
    final community = MockCommunity(_view(JoinMode.open))
      ..identityProblems[_bob] = MockCommunityErrors.identityWarning;
    final batch = await _invite(community, _bob);
    expect(batch.invited, isEmpty);
    expect(batch.stopped, isNull);
    expect(_members(community), {_bob: true});
  });

  test('completing goes on with the next member', () async {
    final community = MockCommunity(
      _view(JoinMode.approval),
      waiting: [_waits(_bob), _waits(_carol), _waits(_dan)],
    )..identityProblems[_bob] = MockCommunityErrors.identityUnproven;
    final task = await community.completeInvites(userIds: [_bob, _carol]);
    final last = await task.progress().last;
    expect((last.done, last.total), (BigInt.from(4), BigInt.from(4)));
    final [bob, carol] = await task.wait();
    expect(bob.userId, _bob);
    expect(bob.invited, isEmpty);
    expect(bob.stopped?.channel, 'files');
    expect(bob.stopped?.error, MockCommunityErrors.identityUnproven);
    expect(carol.stopped, isNull);
    // Bob is where he was: this device did not start on him.
    expect(community.waitingList, [_waits(_bob), _waits(_dan)]);
  });

  test('an identity that changes midway stops this device', () async {
    final community = MockCommunity(
      _view(JoinMode.approval),
      waiting: [_waits(_bob)],
    )..stopInvitesAt = ('general', _changed);
    final [batch] = await _complete(community, [_bob]);
    expect(batch.invited, ['files']);
    expect(batch.stopped?.error, _changed);
    final waiting = community.waitingList.single;
    expect(waiting.channels, ['general']);
    expect(waiting.continuedHere, isFalse);
    expect(waiting.identityChanged, isTrue);

    // Completing asks, and goes on once the user confirmed.
    community.stopInvitesAt = null;
    final [asked] = await _complete(community, [_bob]);
    expect(asked.stopped?.error, _changed);
    expect(community.waitingList.single, waiting);
    await community.confirmIdentity(userId: _bob);

    // On the way it changes again: confirming the last one is not enough.
    community.stopInvitesAt = ('general', _changed);
    await _complete(community, [_bob]);
    community.stopInvitesAt = null;
    final [again] = await _complete(community, [_bob]);
    expect(again.stopped?.error, _changed);
    await community.confirmIdentity(userId: _bob);
    expect((await _complete(community, [_bob])).single.stopped, isNull);
    expect(community.waitingList, isEmpty);
  });

  test('an identity that changes midway is confirmed once', () async {
    final community = MockCommunity(
      _view(JoinMode.approval),
      waiting: [_waits(_bob)],
    );
    for (final error in [_changed, MockCommunityErrors.identityNoRecord]) {
      community.stopInvitesAt = ('general', error);
      expect((await _complete(community, [_bob])).single.stopped?.error, error);
      await community.confirmIdentity(userId: _bob);
      await expectLater(
        community.confirmIdentity(userId: _bob),
        _throwsNotFound,
      );
    }
    community.stopInvitesAt = null;
    expect((await _complete(community, [_bob])).single.stopped, isNull);
    expect(community.waitingList, isEmpty);

    // Anything else is no question.
    community
      ..addWaiting(_waits(_carol))
      ..stopInvitesAt = ('general', MockCommunityErrors.identityUpdating);
    await _complete(community, [_carol]);
    await expectLater(
      community.confirmIdentity(userId: _carol),
      _throwsNotFound,
    );
  });

  test('an invitation that stopped midway asks before it goes on', () async {
    final community = MockCommunity(_view(JoinMode.invite))
      ..stopInvitesAt = ('general', _changed);
    expect((await _invite(community, _bob)).stopped?.error, _changed);
    community.stopInvitesAt = null;
    // The question is about Bob alone.
    expect((await _invite(community, _carol)).stopped, isNull);
    await expectLater(_invite(community, _bob), _throwsChanged);
    await community.confirmIdentity(userId: _bob);
    expect((await _invite(community, _bob)).invited, ['general']);
  });

  test('the own entry is not shown', () async {
    final community = MockCommunity(
      _view(JoinMode.invite),
      waiting: [_waits(_me)],
    );
    expect(await _complete(community, [_me]), isEmpty);
    await expectLater(community.confirmIdentity(userId: _me), _throwsNotFound);
  });
}
