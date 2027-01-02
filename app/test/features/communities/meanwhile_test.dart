// SPDX-License-Identifier: AGPL-3.0-only

// Getting into a community and out of it can take a server some time. What the
// user opens meanwhile stays in front of them, by a notification or a link, and
// the page that waited goes on below.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/create_page.dart';
import 'package:usir_app/features/communities/preview_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';

import 'communities.dart';

void main() {
  const inside = CommunityPage(communityId: hiking);

  /// Opens [page], and something else once the user has done [act] there.
  /// Then the server answers, and the user goes back.
  Future<void> answered(
    WidgetTester tester,
    TestCommunities communities, {
    required Widget page,
    required Future<void> Function() act,
  }) async {
    final answer = communities.answer = Completer<void>();
    await pumpPage(tester, signedIn(communities, chats: _Chats()), page);
    await act();
    await goOnMeanwhile(tester, answer);
  }

  for (final joinMode in [JoinMode.open, JoinMode.approval]) {
    testWidgets('joining: ${joinMode.name}', (tester) async {
      final communities = TestCommunities(
        preview: previewOf(joinMode: joinMode),
      );
      await answered(
        tester,
        communities,
        page: const CommunityPreviewPage(
          communityId: hiking,
          serverName: elsewhere,
        ),
        act: () => tapOn(tester, key('preview.enter')),
      );
      expect(communities.state, isNotNull);
      expect(find.byType(CommunityPage), findsOneWidget);
      await goBack(tester);
      expect(belowPage, findsOneWidget);
    });
  }

  testWidgets('creating one', (tester) async {
    await answered(
      tester,
      TestCommunities(),
      page: const CreateCommunityPage(),
      act: () async {
        await typeInto(tester, key('create.name'), '周末爬山');
        await tapOn(tester, key('create.next'));
        await tapOn(tester, key('create.mode.open'));
        await tapOn(tester, key('create.next'));
        await tapOn(tester, key('create.now'));
      },
    );
    expect(find.byType(CommunityPage), findsOneWidget);
    // The steps are gone, so that nobody creates it once more.
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('leaving', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    );
    await answered(
      tester,
      communities,
      page: inside,
      act: () async {
        await tapOn(tester, key('channels.profile'));
        await tapOn(tester, key('profile.leave'));
        await tapOn(tester, agree);
      },
    );
    expect(communities.state, isA<CommunityState_Left>());
    expect(find.text('已退出'), findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('declining an invitation', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.invited())],
    );
    await answered(
      tester,
      communities,
      page: inside,
      act: () async {
        await tapOn(tester, key('outside.decline'));
        await tapOn(tester, agree);
      },
    );
    expect(communities.state, isNull);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('blocking who sent it', (tester) async {
    final communities = TestCommunities(preview: previewOf())
      ..receiveInvitation(
        hiking,
        by: const CommunityInviter(handle: 'bob', displayName: 'Bob'),
      );
    await answered(
      tester,
      communities,
      page: inside,
      act: () async {
        await tapOn(tester, key('outside.block'));
        await tapOn(tester, agree);
      },
    );
    expect(communities.state, isNull);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('deleting what is left of one', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.left())],
    );
    await answered(
      tester,
      communities,
      page: inside,
      act: () async {
        await tapOn(tester, key('outside.delete'));
        await tapOn(tester, agree);
      },
    );
    expect(communities.state, isNull);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('choosing a nickname', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    );
    await answered(
      tester,
      communities,
      page: const CommunityProfilePage(communityId: hiking),
      act: () async {
        await tapOn(tester, key('community.nickname'));
        await typeInto(tester, key('nickname.field'), '满满');
        communities.inside.answer = communities.answer;
        await tapOn(tester, key('nickname.save'));
      },
    );
    expect(find.byType(CommunityProfilePage), findsOneWidget);
    expect(find.text('满满'), findsOneWidget);
  });
}

/// Private chats where anybody can be blocked.
class _Chats extends MockChatsApi {
  @override
  Future<void> blockAccount({required ChatTarget target}) async {}
}
