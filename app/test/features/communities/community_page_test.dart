// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/channels_page.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/outside_page.dart';
import 'package:usir_app/features/communities/preview_page.dart';

import 'communities.dart';

void main() {
  setUpGoldens();

  const page = CommunityPage(communityId: hiking);

  /// The page for one of the demo communities.
  void demoPicture(String name, DemoCommunity community, {Size? size}) =>
      pageGolden(
        name,
        core: demoCore,
        page: () => CommunityPage(communityId: community.id),
        size: size ?? phone,
      );

  demoPicture(
    'community_invited',
    DemoCommunity.invited,
    size: const Size(360, 900),
  );
  demoPicture('community_applied', DemoCommunity.applied);
  demoPicture('community_removed', DemoCommunity.removed);

  pageGolden('community_gone', page: () => page);

  // Every other way to be outside, below each other.
  pageGolden(
    'community_outside',
    page: () => UsirPage(
      title: '',
      children: [
        for (final community in [
          communityIn(const CommunityState.rejected(), reason: '目前只接受本市的朋友。'),
          communityIn(const CommunityState.rejected()),
          communityIn(
            const CommunityState.joinUndone(
              limit: JoinLimit.members,
              max: 5000,
            ),
          ),
          communityIn(
            const CommunityState.joinUndone(
              limit: JoinLimit.joinedCommunities,
              max: 200,
            ),
          ),
          communityIn(const CommunityState.joinUndone()),
          communityIn(const CommunityState.left(), wasIn: true),
          communityIn(const CommunityState.left()),
          communityIn(
            const CommunityState.removed(byOperator: true),
            wasIn: true,
          ),
          communityIn(
            const CommunityState.banned(byOperator: false),
            reason: '多次发布广告。',
            wasIn: true,
          ),
          communityIn(const CommunityState.banned(byOperator: true)),
          communityIn(CommunityState.dissolved(atMs: before(Duration.zero))),
        ])
          CommunityStanding(community: community),
      ],
    ),
    size: const Size(360, 1320),
  );

  testWidgets('accepts an invitation, and then shows the community', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.invited())],
    );
    await pumpPage(tester, signedIn(communities), page);
    expect(key('outside.unchecked'), findsOneWidget);
    await tapOn(tester, key('outside.accept'));
    expect(communities.state, isA<CommunityState_Member>());
    expect(find.byType(OutsidePage), findsNothing);
    expect(find.byType(Channels), findsOneWidget);
    // Nobody was asked what the community is like before that.
    expect(communities.previewsAsked, 0);
  });

  testWidgets('says why an invitation cannot be accepted', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.invited())],
      error: MockCommunityErrors.limitExceeded,
    );
    await pumpPage(tester, signedIn(communities), page);
    await tapOn(tester, key('outside.accept'));
    expect(find.text('到了服务器的上限，现在不行。'), findsOneWidget);
    expect(communities.state, isA<CommunityState_Invited>());
    // The next try takes the reason away.
    communities.previewErrors.clear();
    await tapOn(tester, key('outside.accept'));
    expect(communities.state, isA<CommunityState_Member>());
  });

  testWidgets('declines an invitation after a question', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.invited())],
    );
    await pumpPage(tester, signedIn(communities), page);
    await tapOn(tester, key('outside.decline'));
    await tapOn(tester, refuse);
    expect(communities.state, isA<CommunityState_Invited>());

    await tapOn(tester, key('outside.decline'));
    await tapOn(tester, agree);
    expect(communities.state, isNull);
    expect(belowPage, findsOneWidget);
    expect(find.text('已拒绝'), findsOneWidget);
  });

  testWidgets('stays open when declining fails', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.invited())],
    )..leaveError = offline;
    await pumpPage(tester, signedIn(communities), page);
    await tapOn(tester, key('outside.decline'));
    await tapOn(tester, agree);
    expect(find.byType(OutsidePage), findsOneWidget);
    expect(find.byType(NoticeCard), findsNWidgets(3));
  });

  testWidgets('withdraws an application, which can be sent again', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.applied())],
      preview: previewOf(),
    );
    await pumpPage(tester, signedIn(communities), page);
    await tapOn(tester, key('outside.withdraw'));
    await tapOn(tester, agree);
    expect(communities.state, isA<CommunityState_Left>());
    expect(find.text('没有加入'), findsOneWidget);

    await tapOn(tester, key('outside.again'));
    expect(find.byType(CommunityPreviewPage), findsOneWidget);
    await tapOn(tester, key('preview.enter'));
    expect(communities.state, isA<CommunityState_Applied>());
  });

  testWidgets('says who removed the user and why', (tester) async {
    final communities = TestCommunities(
      views: [
        communityIn(
          const CommunityState.removed(byOperator: true),
          reason: '违反了服务器的规则。',
          wasIn: true,
        ),
      ],
    );
    await pumpPage(tester, signedIn(communities), page);
    expect(
      find.text('由服务器运营者执行\n理由：违反了服务器的规则。\n以前收到的内容还在这部手机上。'),
      findsOneWidget,
    );
    expect(key('outside.again'), findsOneWidget);

    final community = communities.community(hiking)!;
    community.out(const CommunityState.banned(byOperator: false));
    await settle(tester);
    expect(find.text('你被社群拉黑了'), findsOneWidget);
    expect(find.textContaining('由服务器运营者执行'), findsNothing);
    expect(key('outside.again'), findsNothing);
  });

  testWidgets('has the way back in where a server blocked the community', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
      preview: previewOf(),
    );
    await pumpPage(tester, signedIn(communities), page);
    communities.block(hiking, CommunityBlock.serverHere);
    await settle(tester);
    expect(find.text('你被移出了社群'), findsOneWidget);
    expect(find.text('以前收到的内容还在这部手机上。'), findsOneWidget);

    await tapOn(tester, key('outside.again'));
    expect(find.byType(CommunityPreviewPage), findsOneWidget);
    expect(key('preview.known'), findsNothing);
  });

  testWidgets('changes nothing while the account can only be read', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.invited())],
    );
    await pumpPage(
      tester,
      signedIn(communities, phase: SessionPhase.readOnly),
      page,
    );
    expect(find.byType(StatusBanner), findsOneWidget);
    expect(canTap(tester, key('outside.accept')), isFalse);
    expect(canTap(tester, key('outside.decline')), isFalse);
  });

  testWidgets('cuts what an invitation says to what servers allow', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [
            communityIn(
              const CommunityState.invited(),
              name: '\u202e山\n${'高' * 100}',
              description: '远' * 2000,
            ),
          ],
        ),
      ),
      page,
    );
    expect(find.text('山 ${'高' * 61}…'), findsOneWidget);
    expect(find.text('${'远' * 999}…'), findsOneWidget);
  });
}
