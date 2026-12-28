// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/members_page.dart';
import 'package:usir_app/features/communities/nickname_page.dart';
import 'package:usir_app/features/communities/outside_page.dart';
import 'package:usir_app/features/communities/own_picture_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';
import 'package:usir_app/features/reports/sent_reports_page.dart';

import 'communities.dart';

void main() {
  setUpGoldens();

  const page = CommunityProfilePage(communityId: hiking);

  /// The channels, from which the user comes to the profile.
  const inside = CommunityPage(communityId: hiking);

  pageGolden(
    'profile_encrypted',
    core: demoCore,
    page: () => CommunityProfilePage(communityId: DemoCommunity.hiking.id),
    size: const Size(360, 1180),
  );
  pageGolden(
    'profile_open',
    core: demoCore,
    page: () => CommunityProfilePage(communityId: DemoCommunity.games.id),
    size: const Size(360, 1300),
  );

  pageGolden(
    'profile_closing',
    core: () {
      final core = demoCore();
      core.communitiesApi
          .community(DemoCommunity.hiking.id)!
          .close(dissolvesAtMs: dissolution);
      return core;
    },
    page: () => CommunityProfilePage(communityId: DemoCommunity.hiking.id),
    size: const Size(360, 1180),
  );

  testWidgets('leads to the members and to the nickname', (tester) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [communityIn(const CommunityState.member())],
          members: [memberIn('me', '小满')],
        ),
      ),
      page,
    );
    await tapOn(tester, key('profile.members'));
    expect(find.byType(MembersPage), findsOneWidget);
    await goBack(tester);
    await tapOn(tester, key('community.nickname'));
    expect(find.byType(NicknamePage), findsOneWidget);
  });

  testWidgets('leads to what the user reported', (tester) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(views: [communityIn(const CommunityState.member())]),
      ),
      page,
    );
    await tapOn(tester, key('profile.reports'));
    expect(find.byType(SentReportsPage), findsOneWidget);
    expect(find.text('没有举报'), findsOneWidget);
  });

  testWidgets('leaves a community after a question', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    )..leaveError = offline;
    await pumpPage(tester, signedIn(communities), inside);
    await tapOn(tester, key('channels.profile'));
    await tapOn(tester, key('profile.leave'));
    expect(find.textContaining('要重新申请或者等人邀请'), findsOneWidget);
    await tapOn(tester, agree);
    expect(communities.state, isA<CommunityState_Member>());
    expect(find.textContaining('网络'), findsOneWidget);

    communities.leaveError = null;
    await tapOn(tester, key('profile.leave'));
    await tapOn(tester, agree);
    expect(communities.state, isA<CommunityState_Left>());
    // The page below says where the user is now.
    expect(find.byType(CommunityProfilePage), findsNothing);
    expect(find.byType(OutsidePage), findsOneWidget);
    expect(find.text('已退出'), findsOneWidget);
  });

  testWidgets('does not let the owner leave', (tester) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [
            communityIn(
              const CommunityState.member(),
              role: CommunityRole.owner,
            ),
          ],
        ),
      ),
      page,
    );
    await tester.scrollUntilVisible(find.textContaining('群主不能退出'), 100);
    expect(key('profile.leave'), findsNothing);
  });

  testWidgets('says that the community is being closed, and leaves little', (
    tester,
  ) async {
    // The whole page at once.
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 1600);
    addTearDown(tester.view.reset);
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    );
    await pumpPage(tester, signedIn(communities), page);
    expect(key('profile.closing'), findsNothing);
    expect(key('profile.code'), findsOneWidget);

    communities.inside.close(dissolvesAtMs: dissolution);
    await settle(tester);
    expect(
      find.descendant(
        of: key('profile.closing'),
        matching: find.text(
          '服务器的运营者正在关闭它，2026年7月8日 14:30 解散，在那之前可能撤销。\n'
          '现在谁也不能发言和改设置，以前的内容还能看。',
        ),
      ),
      findsOneWidget,
    );
    // Nobody gets in with the link.
    expect(key('profile.code'), findsNothing);
    await tapOn(tester, key('community.nickname'));
    expect(find.byType(NicknamePage), findsNothing);
    await tapOn(tester, key('community.picture'));
    expect(find.byType(OwnPicturePage), findsNothing);
    // What concerns nobody else, or helps, is still there.
    await tapOn(tester, key('profile.mute'));
    expect(communities.inside.current.mute!.muted, isTrue);
    await tapOn(tester, key('profile.reports'));
    expect(find.byType(SentReportsPage), findsOneWidget);
    expect(key('admin.closing'), findsNothing);
    await goBack(tester);

    communities.inside.close(dissolvesAtMs: null);
    await settle(tester);
    expect(key('profile.closing'), findsNothing);
    expect(key('profile.code'), findsOneWidget);
    await tapOn(tester, key('community.nickname'));
    expect(find.byType(NicknamePage), findsOneWidget);
    await goBack(tester);

    communities.inside.close(dissolvesAtMs: dissolution);
    await settle(tester);
    await tapOn(tester, key('profile.leave'));
    await tapOn(tester, agree);
    expect(communities.state, isA<CommunityState_Left>());
  });

  testWidgets('leaves the owner of a closing community one way out', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [
        communityIn(const CommunityState.member(), role: CommunityRole.owner),
      ],
    );
    communities.inside.close(dissolvesAtMs: dissolution);
    await pumpPage(tester, signedIn(communities), page);
    await tester.scrollUntilVisible(find.textContaining('群主不能退出'), 100);
    expect(find.text('群主不能退出，不过现在就可以解散它。'), findsOneWidget);
    expect(key('profile.leave'), findsNothing);
  });

  testWidgets('turns the notifications of a community off and on', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [
        communityIn(const CommunityState.member(), joinMode: JoinMode.open),
      ],
    );
    MuteState now() => communities.inside.current.mute!;
    await pumpPage(tester, signedIn(communities), page);
    expect(key('profile.mentions'), findsNothing);

    await tapOn(tester, key('profile.mute'));
    expect(now(), const MuteState(muted: true, mentions: true));
    await tapOn(tester, key('profile.mentions'));
    expect(now(), const MuteState(muted: true, mentions: false));

    await tapOn(tester, key('profile.mute'));
    expect(now().muted, isFalse);
    expect(key('profile.mentions'), findsNothing);
  });

  testWidgets('has no choice about mentions where content is encrypted', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    );
    await pumpPage(tester, signedIn(communities), page);
    await tapOn(tester, key('profile.mute'));
    expect(communities.inside.current.mute!.muted, isTrue);
    expect(key('profile.mentions'), findsNothing);
  });

  testWidgets('says why the notifications stay as they are', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    )..openError = offline;
    await pumpPage(tester, signedIn(communities), page);
    await tapOn(tester, key('profile.mute'));
    expect(tester.widget<Switch>(find.byType(Switch)).value, isFalse);
    expect(find.textContaining('网络'), findsOneWidget);
  });

  testWidgets('changes nothing while the account can only be read', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    );
    await pumpPage(
      tester,
      signedIn(communities, phase: SessionPhase.readOnly),
      page,
    );
    await tapOn(tester, key('community.nickname'));
    expect(find.byType(NicknamePage), findsNothing);
    await tapOn(tester, key('profile.mute'));
    expect(communities.inside.current.mute!.muted, isFalse);
    await tapOn(tester, key('profile.leave'));
    expect(agree, findsNothing);
  });

  testWidgets('a suspended account can still mute the community and leave it', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    );
    final core = signedIn(communities)..phone.suspend(MockPhone.suspension());
    await pumpPage(tester, core, page);
    // That one the others would see.
    await tapOn(tester, key('community.nickname'));
    expect(find.byType(NicknamePage), findsNothing);

    await tapOn(tester, key('profile.mute'));
    expect(communities.inside.current.mute!.muted, isTrue);
    await tapOn(tester, key('profile.leave'));
    await tapOn(tester, agree);
    expect(communities.state, isA<CommunityState_Left>());
  });
}
