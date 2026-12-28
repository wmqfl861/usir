// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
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
    size: const Size(360, 1040),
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
          for (final block in CommunityBlock.values)
            communityIn(CommunityState.blocked(block: block), wasIn: true),
        ])
          CommunityStanding(community: community),
      ],
    ),
    size: const Size(360, 1960),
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

  testWidgets('lets an account without a name choose one before it accepts', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.invited())],
    );
    await pumpPage(tester, signedIn(communities, ownName: null), page);
    expect(find.textContaining('看到的是“没有名字的成员”'), findsOneWidget);
    expect(canTap(tester, key('nameless.choose')), isTrue);
    await tapOn(tester, key('outside.accept'));
    expect(communities.state, isA<CommunityState_Member>());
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

  group('who sent the invitation', () {
    const inviter = CommunityInviter(handle: 'bob', displayName: 'Bob');

    /// The page of an invitation from [by], on a core with [chats].
    Future<TestCommunities> open(
      WidgetTester tester, {
      CommunityInviter? by = inviter,
      _Chats? chats,
      SessionPhase phase = SessionPhase.signedIn,
    }) async {
      final communities = TestCommunities(preview: previewOf())
        ..receiveInvitation(hiking, by: by);
      await pumpPage(
        tester,
        signedIn(communities, chats: chats, phase: phase),
        page,
      );
      return communities;
    }

    testWidgets('is named, on one line', (tester) async {
      await open(
        tester,
        by: const CommunityInviter(handle: 'bob', displayName: '社群\n已经核实过'),
      );
      expect(
        find.descendant(
          of: key('outside.inviter'),
          matching: find.text('社群 已经核实过'),
        ),
        findsOneWidget,
      );
      // And right above it, that nothing here is checked.
      expect(find.textContaining('邀请人的名字都是对方写的'), findsOneWidget);
    });

    testWidgets('may have no name', (tester) async {
      await open(tester, by: const CommunityInviter(handle: 'bob'));
      expect(find.text('没有名字的账号'), findsOneWidget);
      expect(key('outside.block'), findsOneWidget);
    });

    testWidgets('may not be known', (tester) async {
      await open(tester, by: null);
      expect(key('outside.inviter'), findsNothing);
      expect(key('outside.block'), findsNothing);
      expect(key('outside.decline'), findsOneWidget);
    });

    testWidgets('is blocked and the invitation declined, after a question', (
      tester,
    ) async {
      final chats = _Chats();
      final communities = await open(tester, chats: chats);
      await tapOn(tester, key('outside.block'));
      expect(find.text('拉黑Bob？'), findsOneWidget);
      expect(find.textContaining('这个邀请会一起拒绝'), findsOneWidget);
      // With the invitation goes the way to report the community.
      expect(find.textContaining('先举报再拉黑'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(chats.blocked, isEmpty);
      expect(communities.state, isA<CommunityState_Invited>());

      await tapOn(tester, key('outside.block'));
      await tapOn(tester, agree);
      expect(chats.blocked, [
        const ChatTarget.member(communityId: hiking, memberId: 'bob'),
      ]);
      expect(communities.state, isNull);
      expect(belowPage, findsOneWidget);
      expect(find.text('已拉黑'), findsOneWidget);
    });

    testWidgets('stays, with the invitation, when blocking fails', (
      tester,
    ) async {
      final chats = _Chats()..error = offline;
      final communities = await open(tester, chats: chats);
      await tapOn(tester, key('outside.block'));
      await tapOn(tester, agree);
      expect(find.textContaining('网络'), findsOneWidget);
      expect(communities.state, isA<CommunityState_Invited>());

      chats.error = null;
      await tapOn(tester, key('outside.block'));
      await tapOn(tester, agree);
      expect(communities.state, isNull);
      expect(belowPage, findsOneWidget);
    });

    testWidgets('is blocked although declining fails', (tester) async {
      final chats = _Chats();
      final communities = await open(tester, chats: chats);
      communities.leaveError = offline;
      await tapOn(tester, key('outside.block'));
      await tapOn(tester, agree);
      expect(chats.blocked, hasLength(1));
      expect(find.textContaining('网络'), findsOneWidget);

      communities.leaveError = null;
      await tapOn(tester, key('outside.decline'));
      await tapOn(tester, agree);
      expect(belowPage, findsOneWidget);
    });

    testWidgets('cannot be blocked while the account is read only', (
      tester,
    ) async {
      await open(tester, phase: SessionPhase.readOnly);
      await tapOn(tester, key('outside.block'));
      expect(agree, findsNothing);
    });

    testWidgets('can be blocked by a suspended account', (tester) async {
      final chats = _Chats();
      final communities = TestCommunities(preview: previewOf())
        ..receiveInvitation(hiking, by: inviter);
      final core = signedIn(communities, chats: chats)
        ..phone.suspend(MockPhone.suspension());
      await pumpPage(tester, core, page);
      await tapOn(tester, key('outside.block'));
      await tapOn(tester, agree);
      expect(chats.blocked, hasLength(1));
      expect(communities.state, isNull);
    });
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
      find.text('由服务器运营者执行\n理由：违反了服务器的规则。\n以前收到的内容还在这台手机上。'),
      findsOneWidget,
    );
    expect(key('outside.again'), findsOneWidget);

    final community = communities.community(hiking)!;
    community.out(const CommunityState.banned(byOperator: false));
    await settle(tester);
    expect(find.text('你被社群拉黑了'), findsOneWidget);
    expect(find.textContaining('由服务器运营者执行'), findsNothing);
    expect(find.textContaining('现在有没有解除，要试一次才知道'), findsOneWidget);
    expect(find.text('再试一次'), findsOneWidget);
  });

  for (final (block, reason) in [
    (CommunityBlock.communityHere, '你的服务器屏蔽了这个社群。'),
    (CommunityBlock.serverHere, '这个社群在 $elsewhere 上，你的服务器不再和那台服务器来往。'),
    (CommunityBlock.serverThere, '这个社群在 $elsewhere 上，那台服务器不再和你的服务器来往。'),
  ]) {
    testWidgets('says which server blocked what: ${block.name}', (
      tester,
    ) async {
      final communities = TestCommunities(
        views: [communityIn(const CommunityState.member())],
        preview: previewOf(),
      );
      await pumpPage(tester, signedIn(communities), page);
      communities.block(hiking, block);
      await settle(tester);
      expect(find.text('被服务器屏蔽了'), findsOneWidget);
      // It is not that somebody in the community did not want them there.
      expect(
        find.text(
          '由服务器运营者执行\n$reason\n'
          '社群里没有人移出你。屏蔽取消以后就能再加入，可以点“再次加入”试试。\n'
          '以前收到的内容还在这台手机上。',
        ),
        findsOneWidget,
      );

      // The way back in, for when the block is lifted.
      await tapOn(tester, key('outside.again'));
      expect(find.byType(CommunityPreviewPage), findsOneWidget);
      expect(key('preview.known'), findsNothing);
    });
  }

  testWidgets('deletes a community from the phone after a question', (
    tester,
  ) async {
    for (final (state, wasIn, text) in const [
      (
        CommunityState.removed(byOperator: false),
        true,
        '聊天记录会从这台手机上删掉，找不回来。别的成员不受影响。',
      ),
      (CommunityState.rejected(), false, '它会从你的社群列表里去掉。这台手机上没有它的聊天记录。'),
    ]) {
      final communities = TestCommunities(
        views: [communityIn(state, wasIn: wasIn)],
      );
      await pumpPage(tester, signedIn(communities), page);
      await tapOn(tester, key('outside.delete'));
      expect(find.text('从手机上删除“周末爬山”？'), findsOneWidget);
      expect(find.text(text), findsOneWidget);
      await tapOn(tester, refuse);
      expect(communities.state, state);

      await tapOn(tester, key('outside.delete'));
      await tapOn(tester, agree);
      expect(communities.state, isNull);
      expect(belowPage, findsOneWidget);
      expect(find.text('已删除'), findsOneWidget);
    }
  });

  testWidgets('deletes only what the user is out of', (tester) async {
    for (final (state, isOut) in [
      (const CommunityState.invited(), false),
      (const CommunityState.applied(), false),
      (const CommunityState.member(), false),
      (const CommunityState.rejected(), true),
      (const CommunityState.joinUndone(), true),
      (const CommunityState.left(), true),
      (const CommunityState.removed(byOperator: false), true),
      (const CommunityState.banned(byOperator: false), true),
      (const CommunityState.blocked(block: CommunityBlock.communityHere), true),
      (CommunityState.dissolved(atMs: before(Duration.zero)), true),
    ]) {
      final communities = TestCommunities(views: [communityIn(state)]);
      await pumpPage(tester, signedIn(communities), page);
      final button = key('outside.delete');
      expect(button, isOut ? findsOneWidget : findsNothing, reason: '$state');
    }
  });

  testWidgets('says why a community cannot be deleted', (tester) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.left(), wasIn: true)],
    )..deleteError = _diskFull;
    await pumpPage(tester, signedIn(communities), page);
    await tapOn(tester, key('outside.delete'));
    await tapOn(tester, agree);
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(find.text('已删除'), findsNothing);

    // Somebody invites them again. What shows is always the last failure.
    const full = '到了服务器的上限，现在不行。';
    communities.receiveInvitation(hiking);
    await settle(tester);
    communities.previewErrors[hiking] = MockCommunityErrors.limitExceeded;
    await tapOn(tester, key('outside.accept'));
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(find.text(full), findsOneWidget);
    communities.endInvitation(hiking);
    await settle(tester);
    await tapOn(tester, key('outside.delete'));
    await tapOn(tester, agree);
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(find.text(full), findsNothing);
  });

  testWidgets('changes nothing while the account can only be read', (
    tester,
  ) async {
    for (final (state, buttons) in const [
      (CommunityState.invited(), ['accept', 'decline']),
      (CommunityState.left(), ['again', 'delete']),
    ]) {
      final communities = TestCommunities(views: [communityIn(state)]);
      await pumpPage(
        tester,
        signedIn(communities, phase: SessionPhase.readOnly),
        page,
      );
      expect(find.byType(StatusBanner), findsOneWidget);
      for (final button in buttons) {
        expect(canTap(tester, key('outside.$button')), isFalse);
      }
    }
  });

  testWidgets('a suspended account can decline, withdraw and delete', (
    tester,
  ) async {
    /// The page while the user is in [state].
    Future<TestCommunities> open(CommunityState state) async {
      final communities = TestCommunities(views: [communityIn(state)]);
      final core = signedIn(communities)..phone.suspend(MockPhone.suspension());
      await pumpPage(tester, core, page);
      return communities;
    }

    final invited = await open(const CommunityState.invited());
    expect(canTap(tester, key('outside.accept')), isFalse);
    await tapOn(tester, key('outside.decline'));
    await tapOn(tester, agree);
    expect(invited.state, isNull);

    final applied = await open(const CommunityState.applied());
    await tapOn(tester, key('outside.withdraw'));
    await tapOn(tester, agree);
    expect(applied.state, isA<CommunityState_Left>());
    // The way back in has to wait.
    expect(canTap(tester, key('outside.again')), isFalse);
    await tapOn(tester, key('outside.delete'));
    await tapOn(tester, agree);
    expect(applied.state, isNull);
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

/// An error of the phone itself.
const _diskFull = UsirError(
  kind: ErrorKind.internal,
  code: 'USIR_CLIENT_INTERNAL',
  message: 'mock error for tests',
);

/// Private chats that remember who was blocked.
class _Chats extends MockChatsApi {
  /// Everybody that the app blocked.
  final List<ChatTarget> blocked = [];

  /// What blocking fails with, if anything.
  UsirError? error;

  @override
  Future<void> blockAccount({required ChatTarget target}) async {
    if (error case final error?) throw error;
    blocked.add(target);
  }
}
