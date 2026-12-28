// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/community_admin/applications_page.dart';
import 'package:usir_app/features/community_admin/waiting_page.dart';

import '../../support/fake_system.dart';
import 'people.dart';

const _question = '你平时多久爬一次山？走过哪些路线？';

final _noors = applicationOf(
  noor,
  'Noor',
  answer: '两周一次，走过云台和大圣山的环线。',
  since: const Duration(hours: 9),
);
final _songcis = applicationOf(songci, '宋词');

/// [hiking] with the applications of [noor] and [songci].
TestCommunities _communities({
  CommunityView? view,
  List<JoinApplication>? applications,
}) {
  final waiting = applications ?? [_noors, _songcis];
  return TestCommunities(
    views: [view ?? managed(applications: waiting.length, question: _question)],
    applications: waiting,
  );
}

const _page = ApplicationsPage(communityId: hiking);

/// The mock core of a picture, and what the test does with [hiking] there.
class _Shown {
  late TestCommunities communities;

  MockUsirApp core([void Function(MockCommunity community)? prepare]) {
    communities = _communities();
    prepare?.call(communities.inside);
    return signedIn(communities);
  }
}

final _approveNoor = key('approve.$noor');
final _approveSongci = key('approve.$songci');
final _rejectNoor = key('reject.$noor');

/// The card of one applicant.
Finder _in(String user, Finder what) =>
    find.descendant(of: key('kept.$user'), matching: what);

void main() {
  setUpGoldens();

  final shown = _Shown();

  pageGolden('applications', page: () => _page, core: shown.core);

  pageGolden(
    'applications_sending',
    page: () => _page,
    core: () => shown.core((community) => community.holdInvites = true),
    act: (tester) async {
      await tapOn(tester, _approveNoor);
      await send(tester, shown.communities.inside.inviteTasks.last, 2);
      await tapOn(tester, _approveSongci);
    },
  );

  pageGolden(
    'applications_identity',
    page: () => _page,
    core: () => shown.core(
      (community) => community.identityProblems
        ..[noor] = MockCommunityErrors.identityChanged
        ..[songci] = MockCommunityErrors.identityUnproven,
    ),
    act: (tester) async {
      await tapOn(tester, _approveNoor);
      await tapOn(tester, _approveSongci);
    },
  );

  pageGolden(
    'applications_ended',
    page: () => _page,
    core: () => shown.core(
      (community) => community.stopInvitesAt = ('routes', offline),
    ),
    act: (tester) async {
      await tapOn(tester, _approveNoor);
      await tapOn(tester, key('reject.$songci'));
      await tapOn(tester, key('reason.send'));
    },
  );

  pageGolden(
    'applications_reject',
    page: () => _page,
    core: shown.core,
    act: (tester) async {
      await tapOn(tester, _rejectNoor);
      await typeInto(tester, key('reason.field'), '目前只接受本市的朋友，欢迎以后再来。');
    },
  );

  pageGolden(
    'applications_none',
    page: () => _page,
    core: () => signedIn(_communities(applications: const [])),
  );

  testWidgets('shows who applied and what they answered', (tester) async {
    await pumpPage(tester, signedIn(_communities()), _page);
    expect(find.text(_question), findsOneWidget);
    expect(_in(noor, find.text('Noor')), findsOneWidget);
    expect(_in(noor, find.text(noor)), findsOneWidget);
    expect(_in(noor, find.text(_noors.answer!)), findsOneWidget);
    expect(_in(songci, find.text('没有回答')), findsOneWidget);
    // What approving gives away.
    expect(find.textContaining('看得到加入之前的内容'), findsOneWidget);
  });

  testWidgets('says that earlier messages stay hidden where they do', (
    tester,
  ) async {
    final view = managed(applications: 2, historyVisible: false);
    await pumpPage(tester, signedIn(_communities(view: view)), _page);
    expect(find.textContaining('对方看不到'), findsOneWidget);
    // Nobody was asked anything.
    expect(find.text('没有回答'), findsNothing);
    expect(find.text('入群问题'), findsNothing);
  });

  testWidgets('lets in who is approved, and says so', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    final community = communities.inside;
    expect(community.applicationList, [_songcis]);
    expect(community.memberList.single.userId, noor);
    expect(community.waitingList, isEmpty);
    // The card stays where it is, and the next one does not move up.
    expect(_in(noor, find.textContaining('已同意')), findsOneWidget);
    expect(_approveNoor, findsNothing);
    expect(
      tester.getTopLeft(key('kept.$noor')).dy,
      lessThan(tester.getTopLeft(key('kept.$songci')).dy),
    );
  });

  testWidgets('says how far the invitations are, one person at a time', (
    tester,
  ) async {
    final communities = _communities();
    final community = communities.inside..holdInvites = true;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    await tapOn(tester, _approveSongci);
    expect(_in(noor, find.text('正在邀请进社群')), findsOneWidget);
    expect(_in(noor, find.text('0 / 5')), findsOneWidget);
    expect(_in(songci, find.textContaining('在排队')), findsOneWidget);

    await send(tester, community.inviteTasks.first, 1);
    community.inviteTasks.first.rateLimit();
    await settle(tester);
    expect(_in(noor, find.text('1 / 5')), findsOneWidget);
    expect(_in(noor, find.textContaining('服务器要求等一会儿')), findsOneWidget);

    community.inviteTasks.first.sendAll();
    await settle(tester);
    expect(_in(noor, find.textContaining('已同意')), findsOneWidget);
    expect(_in(songci, find.text('正在邀请进社群')), findsOneWidget);
    community.inviteTasks.last.sendAll();
    await settle(tester);
    expect(_in(songci, find.textContaining('已同意')), findsOneWidget);
  });

  testWidgets('knows what is on its way after the page was left', (
    tester,
  ) async {
    final communities = _communities();
    final community = communities.inside..holdInvites = true;
    final core = signedIn(communities);
    await pumpPage(tester, core, _page);
    await tapOn(tester, _approveNoor);
    await goBack(tester);
    await tester.tap(belowPage);
    await settle(tester);
    expect(_approveNoor, findsNothing);
    expect(_in(noor, find.text('正在邀请进社群')), findsOneWidget);

    // It ends while nobody looks, and nothing is said about it later.
    await goBack(tester);
    community.inviteTasks.last.sendAll();
    await settle(tester);
    await tester.tap(belowPage);
    await settle(tester);
    expect(key('kept.$noor'), findsNothing);
    expect(key('kept.$songci'), findsOneWidget);
  });

  testWidgets('tells the next account on this phone nothing', (tester) async {
    final communities = _communities();
    final community = communities.inside
      ..holdInvites = true
      ..approvalError = full;
    final core = signedIn(communities);
    await pumpPage(tester, core, _page);
    await tapOn(tester, _approveNoor);
    await goBack(tester);
    community.inviteTasks.last.sendAll();
    await settle(tester);

    final session = core.session.value;
    core.session.value = const SessionState(phase: SessionPhase.signedOut);
    await settle(tester);
    core.session.value = session;
    await settle(tester);
    await tester.tap(belowPage);
    await settle(tester);
    expect(_approveNoor, findsOneWidget);
    expect(find.textContaining('最多 5,000 人'), findsNothing);
  });

  testWidgets('says later why somebody could not be let in', (tester) async {
    final communities = _communities();
    final community = communities.inside
      ..holdInvites = true
      ..approvalError = full;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    await goBack(tester);
    community.inviteTasks.last.sendAll();
    await settle(tester);

    await tester.tap(belowPage);
    await settle(tester);
    expect(_in(noor, find.textContaining('最多 5,000 人')), findsOneWidget);
    // Once the user has seen it, they are asked again.
    await goBack(tester);
    await tester.tap(belowPage);
    await settle(tester);
    expect(_approveNoor, findsOneWidget);
  });

  testWidgets('an approval can be taken back while nothing is out', (
    tester,
  ) async {
    final communities = _communities();
    final community = communities.inside..holdInvites = true;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    await tapOn(tester, key('invite.stop'));
    expect(community.inviteTasks.single.ended, isTrue);
    expect(community.applicationList, hasLength(2));
    expect(_approveNoor, findsOneWidget);
    expect(_rejectNoor, findsOneWidget);
  });

  testWidgets('what is left after a stop is on another list', (tester) async {
    final communities = _communities();
    final community = communities.inside..holdInvites = true;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    await send(tester, community.inviteTasks.last, 2);
    await tapOn(tester, key('invite.stop'));
    expect(_in(noor, find.textContaining('停下来了')), findsOneWidget);
    expect(_in(noor, _rejectNoor), findsNothing);

    await tapOn(tester, key('invite.rest'));
    expect(find.byType(WaitingPage), findsOneWidget);
    expect(key('complete.$noor'), findsOneWidget);
  });

  testWidgets('goes on by itself when the network stops it half way', (
    tester,
  ) async {
    final communities = _communities();
    communities.inside.stopInvitesAt = ('general', offline);
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    expect(communities.inside.waitingList.single.continuedHere, isTrue);
    expect(_in(noor, find.text('社群的邀请发出去了，有的频道还没有')), findsOneWidget);
    // Nothing about what to do: the user has nothing to do.
    expect(_in(noor, find.text('这台手机过一会儿会接着发，不用你做什么。')), findsOneWidget);
    expect(_in(noor, keyStarting('invite.')), findsNothing);
  });

  testWidgets('says that the server hands over no more today', (tester) async {
    final communities = _communities();
    communities.inside.stopInvitesAt = (
      'news',
      MockCommunityErrors.budgetSpent,
    );
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    expect(
      _in(noor, find.textContaining('今天能交出去的历史消息到了服务器的上限')),
      findsOneWidget,
    );
    expect(_in(noor, find.textContaining('会接着发')), findsOneWidget);
  });

  testWidgets('asks who it is when their identity changed', (tester) async {
    final communities = _communities();
    final community = communities.inside
      ..identityProblems[noor] = MockCommunityErrors.identityChanged;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    expect(_in(noor, find.text('对方的加密身份对不上')), findsOneWidget);
    expect(community.applicationList, hasLength(2));
    // Asking again without an answer leads nowhere, but they can be turned
    // down.
    expect(_approveNoor, findsNothing);
    expect(_rejectNoor, findsOneWidget);

    await tapOn(tester, key('invite.confirm'));
    await tester.tap(refuse);
    await settle(tester);
    expect(community.applicationList, hasLength(2));

    await tapOn(tester, key('invite.confirm'));
    await tapOn(tester, agree);
    expect(community.applicationList, [_songcis]);
    expect(_in(noor, find.textContaining('已同意')), findsOneWidget);
  });

  testWidgets('asks again when it changed once more', (tester) async {
    final communities = _communities();
    final community = communities.inside
      ..identityProblems[noor] = MockCommunityErrors.identityNoRecord;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    expect(_in(noor, find.text('没有在这台手机上确认过')), findsOneWidget);

    community
      ..identityProblems[noor] = MockCommunityErrors.identityChanged
      ..confirmError = MockCommunityErrors.identityChanged;
    await tapOn(tester, key('invite.confirm'));
    await tapOn(tester, agree);
    expect(community.inviteTasks, hasLength(2));
    expect(_in(noor, find.text('对方的加密身份对不上')), findsOneWidget);
    expect(community.applicationList, hasLength(2));
  });

  testWidgets('goes on when the question was answered elsewhere', (
    tester,
  ) async {
    final communities = _communities();
    final community = communities.inside
      ..identityProblems[noor] = MockCommunityErrors.identityChanged;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    community
      ..identityProblems.clear()
      ..confirmError = MockErrors.notFound;
    await tapOn(tester, key('invite.confirm'));
    await tapOn(tester, agree);
    expect(community.applicationList, [_songcis]);
    expect(_in(noor, find.textContaining('已同意')), findsOneWidget);
  });

  testWidgets('says why confirming did not work', (tester) async {
    final communities = _communities();
    final community = communities.inside
      ..identityProblems[noor] = MockCommunityErrors.identityChanged
      ..confirmError = offline;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    await tapOn(tester, key('invite.confirm'));
    await tapOn(tester, agree);
    expect(_in(noor, find.textContaining('连不上服务器')), findsOneWidget);
    expect(community.inviteTasks, hasLength(1));

    community.confirmError = null;
    await tapOn(tester, key('invite.confirm'));
    await tapOn(tester, agree);
    expect(community.applicationList, [_songcis]);
  });

  testWidgets('nobody poses as an applicant once the user has met them', (
    tester,
  ) async {
    const code = 'usir://u#noor';
    final communities = _communities();
    final community = communities.inside
      ..identityProblems[noor] = MockCommunityErrors.identityWarning;
    final core = signedIn(
      communities,
      links: {
        code: const LinkTarget.user(
          userId: noor,
          serverName: 'usir.test',
          askFirst: false,
        ),
      },
    );
    await pumpPage(tester, core, _page);
    await tapOn(tester, _approveNoor);
    expect(_in(noor, find.text('对方的身份没有通过核对')), findsOneWidget);
    expect(key('invite.confirm'), findsNothing);
    expect(key('invite.retry'), findsNothing);

    await tapOn(tester, key('verify.open'));
    community.identityProblems.clear();
    systemOf(tester).showCode(code);
    await settle(tester);
    await tapOn(tester, key('verify.done'));
    expect(community.applicationList, [_songcis]);
    expect(_in(noor, find.textContaining('已同意')), findsOneWidget);
  });

  testWidgets('tries again when the applicant was not ready', (tester) async {
    for (final (problem, title) in [
      (MockCommunityErrors.identityNotSetUp, '对方还没有设置好加密'),
      (MockCommunityErrors.identityUpdating, '对方正在更换密钥'),
      (MockCommunityErrors.identityUnproven, '对方还拿不出身份证明'),
      (offline, null),
    ]) {
      final communities = _communities();
      final community = communities.inside..identityProblems[noor] = problem;
      await pumpPage(tester, signedIn(communities), _page);
      await tapOn(tester, _approveNoor);
      if (title != null) expect(_in(noor, find.text(title)), findsOneWidget);
      expect(key('invite.confirm'), findsNothing, reason: problem.code);
      expect(community.applicationList, hasLength(2));

      community.identityProblems.clear();
      await tapOn(tester, key('invite.retry'));
      expect(community.applicationList, [_songcis], reason: problem.code);
    }
  });

  testWidgets('turns somebody down for a reason', (tester) async {
    final communities = _communities();
    final community = communities.inside;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _rejectNoor);
    expect(find.text('拒绝“Noor”的申请'), findsOneWidget);

    await typeInto(tester, key('reason.field'), '好' * 501);
    expect(find.text('最多 500 个字'), findsOneWidget);
    expect(canTap(tester, key('reason.send')), isFalse);

    await typeInto(tester, key('reason.field'), ' 目前只接受本市的朋友。 ');
    await tapOn(tester, key('reason.send'));
    expect(community.rejected, [(noor, '目前只接受本市的朋友。')]);
    expect(community.applicationList, [_songcis]);
    expect(_in(noor, find.text('已拒绝。')), findsOneWidget);
    expect(_in(noor, keyStarting('approve.')), findsNothing);

    // Without one.
    await tapOn(tester, key('reject.$songci'));
    await tapOn(tester, key('reason.send'));
    expect(community.rejected.last, (songci, null));
    expect(community.applicationList, isEmpty);
  });

  testWidgets('bans an applicant with the rejection', (tester) async {
    final communities = _communities();
    final community = communities.inside;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _rejectNoor);
    await tapOn(tester, key('reason.further'));
    expect(find.text('拒绝并拉黑'), findsOneWidget);
    await typeInto(tester, key('reason.field'), '反复发布广告。');
    await tapOn(tester, key('reason.send'));
    expect(community.rejected, isEmpty);
    expect(community.applicationList, [_songcis]);
    expect(community.bannedList.single.userId, noor);
    expect(community.bannedList.single.reason, '反复发布广告。');
    expect(_in(noor, find.text('已拒绝，并且拉黑了。')), findsOneWidget);

    // Also somebody who takes the application back at the last moment.
    await tapOn(tester, key('reject.$songci'));
    await tapOn(tester, key('reason.further'));
    community.withdrawApplication(songci);
    await tapOn(tester, key('reason.send'));
    expect(community.bannedList.first.userId, songci);
    expect(_in(songci, find.text('已拒绝，并且拉黑了。')), findsOneWidget);
  });

  testWidgets('turns down who did not pass the check', (tester) async {
    final communities = _communities();
    communities.inside.identityProblems
      ..[noor] = MockCommunityErrors.identityChanged
      ..[songci] = MockCommunityErrors.identityUnproven;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _approveNoor);
    await tapOn(tester, _rejectNoor);
    await tapOn(tester, key('reason.send'));
    expect(communities.inside.applicationList, [_songcis]);
    expect(_in(noor, find.text('已拒绝。')), findsOneWidget);
    // Whoever they were, there is nothing to confirm any more.
    expect(key('invite.confirm'), findsNothing);

    // Another admin was faster.
    await tapOn(tester, _approveSongci);
    expect(_in(songci, key('invite.retry')), findsOneWidget);
    communities.inside.withdrawApplication(songci);
    await settle(tester);
    expect(_in(songci, find.textContaining('这份申请已经不在了')), findsOneWidget);
    expect(key('invite.retry'), findsNothing);
  });

  testWidgets('says why turning somebody down did not work', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, _rejectNoor);
    communities.inside.withdrawApplication(noor);
    await tapOn(tester, key('reason.send'));
    expect(find.textContaining('这份申请已经不在了'), findsOneWidget);
    await goBack(tester);
    expect(_in(noor, find.textContaining('这份申请已经不在了')), findsOneWidget);
  });

  testWidgets('nobody takes the place of another', (tester) async {
    tester.view.physicalSize = const Size(800, 2400);
    addTearDown(tester.view.reset);
    final communities = _communities();
    final community = communities.inside;
    await pumpPage(tester, signedIn(communities), _page);
    final place = tester.getTopLeft(_approveSongci);

    community
      ..withdrawApplication(noor)
      ..receiveApplication(
        applicationOf('@ulate:usir.test', '晚到', since: Duration.zero),
      );
    await settle(tester);
    expect(_in(noor, find.textContaining('这份申请已经不在了')), findsOneWidget);
    expect(_approveNoor, findsNothing);
    // A tap that was meant for one button does not land on another.
    final moved = tester.getTopLeft(_approveSongci) - place;
    expect(moved.dx, 0);
    expect(moved.dy.abs(), lessThan(minTapHeight));
    await tapOn(tester, key('approve.@ulate:usir.test'));
    expect(community.applicationList, [_songcis]);

    // Whoever applies again can be let in again.
    community.receiveApplication(
      applicationOf(noor, 'Noor', since: Duration.zero),
    );
    await settle(tester);
    await tapOn(tester, _approveNoor);
    expect(community.applicationList, [_songcis]);
    expect(_in(noor, find.textContaining('已同意')), findsOneWidget);
  });

  testWidgets('reviews nothing where there is nothing to review', (
    tester,
  ) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    expect(_approveNoor, findsOneWidget);
    communities.inside.current = managed(role: CommunityRole.member);
    await settle(tester);
    expect(find.text('现在不能审核申请'), findsOneWidget);
    expect(keyStarting('approve.'), findsNothing);
  });

  testWidgets('decides nothing on a phone that can only read', (tester) async {
    await pumpPage(
      tester,
      signedIn(_communities(), phase: SessionPhase.readOnly),
      _page,
    );
    expect(canTap(tester, _approveNoor), isFalse);
    expect(canTap(tester, _rejectNoor), isFalse);
  });
}
