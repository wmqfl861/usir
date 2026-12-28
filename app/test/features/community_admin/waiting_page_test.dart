// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/features/community_admin/waiting_page.dart';

import 'people.dart';

const _page = WaitingPage(communityId: hiking);

/// The members of [hiking] who have not been invited into every channel.
final _noors = waitingFor(noor, 'Noor', ['general', 'routes']);
final _songcis = waitingFor(
  songci,
  '宋词',
  ['news', 'general', 'routes', 'files'],
  since: const Duration(days: 1, hours: 2),
  changed: true,
);
final _here = waitingFor('@uhere:usir.test', '阿杰', ['routes'], here: true);

TestCommunities _communities([List<WaitingMember>? waiting]) => TestCommunities(
  views: [managed()],
  members: [
    memberIn('noor', 'Noor', viewer: CommunityRole.admin),
    memberIn('here', '阿杰', viewer: CommunityRole.admin),
  ],
  waiting: waiting ?? [_noors, _songcis, _here],
);

final _completeNoor = key('complete.$noor');
final _completeSongci = key('complete.$songci');

Finder _in(String user, Finder what) =>
    find.descendant(of: key('kept.$user'), matching: what);

/// The user sends what is missing to one of them, and is sure about it.
Future<void> _complete(WidgetTester tester, Finder button) async {
  await tapOn(tester, button);
  await tapOn(tester, agree);
}

void main() {
  setUpGoldens();

  pageGolden(
    'waiting',
    page: () => _page,
    core: () => signedIn(_communities()),
  );

  pageGolden(
    'waiting_more',
    page: () => _page,
    core: () => signedIn(_communities()),
    act: (tester) async {
      await tapOn(tester, _completeSongci);
      await tapOn(tester, agree);
      await tester.drag(find.byType(ListView), const Offset(0, -3000));
      await settle(tester);
    },
  );

  pageGolden(
    'waiting_ask',
    page: () => _page,
    core: () => signedIn(_communities()),
    act: (tester) => tapOn(tester, _completeNoor),
  );

  testWidgets('sends nothing before the user is sure', (tester) async {
    final communities = _communities();
    final community = communities.inside;
    await pumpPage(tester, signedIn(communities), _page);
    // Not even when time passes.
    await tester.pump(const Duration(hours: 1));
    expect(community.inviteTasks, isEmpty);

    await tapOn(tester, _completeNoor);
    expect(find.text('给“Noor”补发邀请？'), findsOneWidget);
    await tester.tap(refuse);
    await settle(tester);
    expect(community.inviteTasks, isEmpty);
    expect(community.waitingList, hasLength(3));

    await _complete(tester, _completeNoor);
    expect(community.waitingList, isNot(contains(_noors)));
    expect(community.waitingList, hasLength(2));
    expect(_in(noor, find.text('都发出去了。')), findsOneWidget);
  });

  testWidgets('names the channels and who it is', (tester) async {
    await pumpPage(tester, signedIn(_communities()), _page);
    expect(_in(noor, find.text(noor)), findsOneWidget);
    expect(_in(noor, find.text('综合聊天')), findsOneWidget);
    expect(_in(noor, find.text('路线讨论')), findsOneWidget);
    expect(_in(noor, find.text('群公告')), findsNothing);
  });

  testWidgets('one at a time, and there is no button for all', (tester) async {
    final communities = _communities();
    final community = communities.inside..holdInvites = true;
    await pumpPage(tester, signedIn(communities), _page);
    await _complete(tester, _completeNoor);
    await send(tester, community.inviteTasks.last, 1);
    expect(_in(noor, find.text('正在发各个频道的邀请')), findsOneWidget);
    expect(_in(noor, find.text('1 / 2')), findsOneWidget);
    expect(community.waitingList, hasLength(3));

    // Taken back: they still wait for the channel that is left.
    await tapOn(tester, key('invite.stop'));
    expect(community.waitingList, hasLength(3));
    expect(_completeNoor, findsOneWidget);
    expect(_in(noor, find.text('综合聊天')), findsNothing);
    expect(_in(noor, find.text('路线讨论')), findsOneWidget);
  });

  testWidgets('has nothing to ask about those this phone goes on with', (
    tester,
  ) async {
    final communities = _communities([_here]);
    await pumpPage(tester, signedIn(communities), _page);
    expect(find.textContaining('这台手机过一会儿会接着发'), findsOneWidget);
    expect(keyStarting('complete.'), findsNothing);
  });

  testWidgets('goes on by itself when the network fails', (tester) async {
    final communities = _communities([_noors]);
    communities.inside.stopInvitesAt = ('routes', offline);
    await pumpPage(tester, signedIn(communities), _page);
    await _complete(tester, _completeNoor);
    expect(_in(noor, find.textContaining('这台手机过一会儿会接着发')), findsOneWidget);
    expect(_in(noor, keyStarting('invite.')), findsNothing);
    expect(_completeNoor, findsNothing);
  });

  testWidgets('asks about a changed identity before anything goes out', (
    tester,
  ) async {
    final communities = _communities();
    final community = communities.inside;
    await pumpPage(tester, signedIn(communities), _page);
    expect(
      _in(songci, find.textContaining('对方的加密身份对不上，所以这台手机停了下来')),
      findsOneWidget,
    );
    await tapOn(tester, _completeSongci);
    expect(find.text('给“宋词”补发邀请？'), findsOneWidget);
    await tapOn(tester, agree);
    // That was about the member, and not about their identity.
    expect(community.waitingList, contains(_songcis));
    expect(_in(songci, find.text('对方的加密身份对不上')), findsOneWidget);
    expect(_in(songci, find.textContaining('不用你做什么')), findsNothing);

    await tapOn(tester, _in(songci, key('invite.confirm')));
    await tapOn(tester, agree);
    expect(community.waitingList, isNot(contains(_songcis)));
    expect(_in(songci, find.text('都发出去了。')), findsOneWidget);
  });

  testWidgets('stops when an identity changes half way', (tester) async {
    final communities = _communities([_noors]);
    final community = communities.inside
      ..stopInvitesAt = ('routes', MockCommunityErrors.identityChanged);
    await pumpPage(tester, signedIn(communities), _page);
    await _complete(tester, _completeNoor);
    expect(community.waitingList.single.identityChanged, isTrue);
    expect(_in(noor, find.text('对方的加密身份对不上')), findsOneWidget);
    expect(_in(noor, key('invite.confirm')), findsOneWidget);
    expect(_in(noor, find.textContaining('不用你做什么')), findsNothing);
  });

  testWidgets('has nothing to do for those who are gone', (tester) async {
    final communities = _communities([_noors]);
    await pumpPage(tester, signedIn(communities), _page);
    await communities.inside.removeMember(userId: noor);
    await settle(tester);
    expect(_in(noor, find.textContaining('不用补发了')), findsOneWidget);
    expect(_completeNoor, findsNothing);
  });

  testWidgets('asks no more about those who are gone', (tester) async {
    final communities = _communities([_noors]);
    communities.inside.identityProblems[noor] =
        MockCommunityErrors.identityChanged;
    await pumpPage(tester, signedIn(communities), _page);
    await _complete(tester, _completeNoor);
    expect(key('invite.confirm'), findsOneWidget);
    await communities.inside.removeMember(userId: noor);
    await settle(tester);
    expect(_in(noor, find.textContaining('不用补发了')), findsOneWidget);
    expect(key('invite.confirm'), findsNothing);
  });

  testWidgets('is empty when nobody waits', (tester) async {
    await pumpPage(tester, signedIn(_communities(const [])), _page);
    expect(find.text('没有要补发的邀请'), findsOneWidget);
  });

  testWidgets('says that there are more than the list shows', (tester) async {
    final communities = _communities([_noors]);
    final community = communities.inside;
    await pumpPage(tester, signedIn(communities), _page);
    expect(find.textContaining('处理完上面的才显示'), findsNothing);
    community.current = MockCommunity.copyView(
      community.current,
      hints: [const CommunityHint.membersWaiting(count: 1203)],
    );
    await settle(tester);
    expect(find.textContaining('还有 1,202 名成员也在等'), findsOneWidget);
  });

  testWidgets('sends nothing on a phone that can only read', (tester) async {
    final communities = _communities([_noors]);
    await pumpPage(
      tester,
      signedIn(communities, phase: SessionPhase.readOnly),
      _page,
    );
    expect(canTap(tester, _completeNoor), isFalse);
  });
}
