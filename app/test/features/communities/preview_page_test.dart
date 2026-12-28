// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/community_texts.dart';
import 'package:usir_app/features/communities/preview_page.dart';
import 'package:usir_app/features/me/own_code_page.dart';
import 'package:usir_app/generated/usir_error_codes.g.dart';

import 'communities.dart';

void main() {
  setUpGoldens();

  const page = CommunityPreviewPage(communityId: hiking, serverName: elsewhere);
  final linked = CommunityPreviewPage.ofLink(
    const LinkTarget_Community(
      communityId: hiking,
      serverName: elsewhere,
      askFirst: true,
    ),
  );
  const question = '你平时多久爬一次山？走过哪些路线？';

  /// The page for a community with this preview.
  void picture(
    String name, {
    TestCommunities Function()? of,
    Widget page = page,
    Future<void> Function(WidgetTester tester)? act,
    Size size = phone,
    String? ownName = '小雨',
  }) => pageGolden(
    name,
    core: () => signedIn(of?.call() ?? TestCommunities(), ownName: ownName),
    page: () => page,
    act: act,
    size: size,
  );

  picture('preview_ask', page: linked);
  // Opened from the search in the directory.
  picture(
    'preview_card',
    of: () => TestCommunities(preview: previewOf(joinMode: JoinMode.open)),
    page: CommunityPreviewPage.ofCard(
      const DirectoryCard(
        communityId: hiking,
        serverName: elsewhere,
        name: '周末爬山',
        description: '每个周末走一条线，新手友好。集合时间和装备要求看群公告。',
        category: 'outdoors',
        tags: ['爬山', '新手友好', '云台山', '周末', '露营和徒步装备'],
        lang: 'zh-Hans',
        joinMode: JoinMode.open,
        memberCount: 1200,
        updatedAtMs: 0,
      ),
    ),
  );
  picture(
    'preview_open',
    of: () => TestCommunities(preview: previewOf(joinMode: JoinMode.open)),
  );
  picture(
    'preview_approval',
    of: () => TestCommunities(preview: previewOf(question: question)),
    act: (tester) =>
        typeInto(tester, key('preview.answer'), '两周一次，走过云台和大圣山的环线。'),
    size: const Size(360, 920),
  );
  picture(
    'preview_invite',
    of: () => TestCommunities(preview: previewOf(joinMode: JoinMode.invite)),
  );
  picture(
    'preview_full',
    of: () => TestCommunities(
      preview: previewOf(joinMode: JoinMode.open, members: 5000),
    ),
  );
  picture(
    'preview_closing',
    of: () => TestCommunities(
      preview: previewOf(question: question, dissolvesAtMs: dissolution),
    ),
  );
  // As every new account comes here.
  picture(
    'preview_nameless',
    of: () => TestCommunities(preview: previewOf(joinMode: JoinMode.open)),
    ownName: null,
  );
  picture(
    'preview_unreachable',
    of: () => TestCommunities(error: MockCommunityErrors.remoteUnreachable),
  );
  picture(
    'preview_member',
    of: () =>
        TestCommunities(views: [communityIn(const CommunityState.member())]),
  );

  testWidgets('asks no other server before the user agrees', (tester) async {
    final communities = TestCommunities(preview: previewOf());
    await pumpPage(tester, signedIn(communities), linked);
    expect(find.text(elsewhere), findsOneWidget);
    expect(find.text(hiking), findsOneWidget);
    expect(communities.previewsAsked, 0);
    await tapOn(tester, key('preview.goOn'));
    expect(communities.previewsAsked, 1);
    expect(find.text('周末爬山'), findsOneWidget);
    expect(find.text('128 人'), findsOneWidget);
  });

  testWidgets('joins an open community and opens it over the tabs', (
    tester,
  ) async {
    final communities = TestCommunities(
      preview: previewOf(joinMode: JoinMode.open),
    );
    await pumpPage(tester, signedIn(communities), page);
    expect(find.text('任何人可加入，内容不加密'), findsOneWidget);
    await tapOn(tester, key('preview.enter'));
    expect(communities.state, isA<CommunityState_Member>());
    expect(find.byType(CommunityPage), findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('lets an account without a name choose one first', (
    tester,
  ) async {
    final communities = TestCommunities(
      preview: previewOf(joinMode: JoinMode.open),
    );
    final core = signedIn(communities, ownName: null);
    await pumpPage(tester, core, page);
    expect(find.textContaining('看到的是“没有名字的成员”'), findsOneWidget);
    expect(canTap(tester, key('preview.enter')), isTrue);
    await tapOn(tester, key('nameless.choose'));
    await typeInto(tester, key('name.field'), '小雨');
    await tapOn(tester, key('name.save'));
    expect(core.phone.profile.value!.name, '小雨');
    expect(key('nameless'), findsNothing);
    await tapOn(tester, key('preview.enter'));
    expect(communities.state, isA<CommunityState_Member>());
  });

  testWidgets('applies with an answer, which it asks for', (tester) async {
    final communities = TestCommunities(preview: previewOf(question: question));
    await pumpPage(tester, signedIn(communities), page);
    expect(find.text(question), findsOneWidget);
    expect(find.textContaining('回答不加密'), findsOneWidget);
    expect(find.textContaining('名字和账号 ID'), findsOneWidget);
    expect(canTap(tester, key('preview.enter')), isFalse);
    await typeInto(tester, key('preview.answer'), '   ');
    expect(canTap(tester, key('preview.enter')), isFalse);

    await typeInto(tester, key('preview.answer'), ' 两周一次 ');
    await tapOn(tester, key('preview.enter'));
    expect(communities.answers, {hiking: '两周一次'});
    expect(find.byType(CommunityPage), findsOneWidget);
    expect(find.text('已申请，等管理员审核'), findsOneWidget);
  });

  testWidgets('applies without an answer where there is no question', (
    tester,
  ) async {
    final communities = TestCommunities(preview: previewOf());
    await pumpPage(tester, signedIn(communities), page);
    expect(key('preview.answer'), findsNothing);
    await tapOn(tester, key('preview.enter'));
    expect(communities.answers, {hiking: null});
  });

  testWidgets('has no button for a community that only invites', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(TestCommunities(preview: previewOf(joinMode: JoinMode.invite))),
      page,
    );
    expect(key('preview.enter'), findsNothing);
    expect(key('preview.inviteOnly'), findsOneWidget);
    // Those who invite need to know whom.
    await tapOn(tester, key('preview.ownCode'));
    expect(find.byType(OwnCodePage), findsOneWidget);
  });

  testWidgets('knows when a community is full', (tester) async {
    Future<void> show(JoinMode mode, {required int members, int? max}) =>
        pumpPage(
          tester,
          signedIn(
            TestCommunities(
              preview: previewOf(joinMode: mode, members: members, max: max),
            ),
          ),
          page,
        );

    await show(JoinMode.open, members: 5000, max: 5000);
    expect(key('preview.full'), findsOneWidget);
    expect(canTap(tester, key('preview.enter')), isFalse);
    // An application can wait until somebody leaves.
    await show(JoinMode.approval, members: 5000, max: 5000);
    expect(key('preview.full'), findsOneWidget);
    expect(canTap(tester, key('preview.enter')), isTrue);
    await show(JoinMode.open, members: 4999, max: 5000);
    expect(key('preview.full'), findsNothing);
    // Its server does not say how many there can be.
    await show(JoinMode.open, members: 9000);
    expect(key('preview.full'), findsNothing);
    expect(canTap(tester, key('preview.enter')), isTrue);
  });

  testWidgets('looks again when the community has changed', (tester) async {
    final communities = TestCommunities(
      preview: previewOf(joinMode: JoinMode.open),
    );
    await pumpPage(tester, signedIn(communities), page);
    communities.previews[hiking] = previewOf(question: question);
    await tapOn(tester, key('preview.enter'));
    expect(communities.state, isNull);
    expect(find.textContaining('现在不能这样做'), findsOneWidget);
    expect(communities.previewsAsked, 2);
    expect(find.text(question), findsOneWidget);
    expect(find.text('申请加入'), findsOneWidget);
  });

  testWidgets('lets nobody in while the community is being closed', (
    tester,
  ) async {
    for (final mode in JoinMode.values) {
      await pumpPage(
        tester,
        signedIn(
          TestCommunities(
            preview: previewOf(
              joinMode: mode,
              members: 5000,
              question: question,
              dissolvesAtMs: dissolution,
            ),
          ),
          ownName: null,
        ),
        page,
      );
      // What it is like is there as ever.
      expect(find.text('周末爬山'), findsOneWidget);
      expect(
        find.descendant(
          of: key('preview.closing'),
          matching: find.text(
            '服务器的运营者正在关闭它，2026年7月8日 14:30 解散，在那之前可能撤销。\n'
            '现在不能加入，也不能申请。',
          ),
        ),
        findsOneWidget,
      );
      expect(find.byType(TextField), findsNothing);
      expect(key('nameless'), findsNothing);
      for (final part in ['enter', 'full', 'inviteOnly', 'ownCode', 'answer']) {
        expect(key('preview.$part'), findsNothing, reason: part);
      }
    }
  });

  testWidgets('says so when the community is closed meanwhile', (tester) async {
    for (final mode in [JoinMode.open, JoinMode.approval]) {
      final communities = TestCommunities(preview: previewOf(joinMode: mode));
      await pumpPage(tester, signedIn(communities), page);
      communities.previews[hiking] = previewOf(
        joinMode: mode,
        dissolvesAtMs: dissolution,
      );
      await tapOn(tester, key('preview.enter'));
      expect(communities.state, isNull);
      expect(communities.previewsAsked, 2);
      expect(key('preview.closing'), findsOneWidget);
      expect(key('preview.enter'), findsNothing);
    }
  });

  testWidgets('leads those who were invited before to their invitation', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.invited())],
      preview: previewOf(dissolvesAtMs: dissolution),
    );
    await pumpPage(tester, signedIn(communities), page);
    expect(key('preview.closing'), findsNothing);
    await tapOn(tester, key('preview.open'));
    await tapOn(tester, key('outside.accept'));
    expect(communities.state, isA<CommunityState_Member>());
    expect(key('channels.closing'), findsOneWidget);
  });

  testWidgets('tries again where that can help', (tester) async {
    final communities = TestCommunities(
      preview: previewOf(),
      error: MockCommunityErrors.remoteUnreachable,
    );
    await pumpPage(tester, signedIn(communities), page);
    expect(find.textContaining('社群所在的服务器连不上'), findsOneWidget);
    communities.previewErrors.clear();
    await tapOn(tester, key('preview.retry'));
    expect(find.text('周末爬山'), findsOneWidget);

    await pumpPage(
      tester,
      signedIn(TestCommunities(error: MockCommunityErrors.dissolved)),
      page,
    );
    expect(find.text('这个社群已经解散了。'), findsOneWidget);
    expect(key('preview.retry'), findsNothing);
  });

  testWidgets('does not ask about a community that the user is with', (
    tester,
  ) async {
    for (final (state, text, opens) in [
      (const CommunityState.member(), '你已经在这个社群里了。', true),
      (const CommunityState.invited(), '你已经收到这个社群的邀请。', true),
      (const CommunityState.applied(), '你已经申请了，正在等审核。', true),
      (
        CommunityState.dissolved(atMs: before(Duration.zero)),
        '这个社群已经解散了。',
        false,
      ),
    ]) {
      final communities = TestCommunities(
        views: [communityIn(state)],
        preview: previewOf(),
      );
      await pumpPage(tester, signedIn(communities), page);
      expect(find.text(text), findsOneWidget);
      expect(communities.previewsAsked, 0);
      expect(key('preview.open'), opens ? findsOneWidget : findsNothing);
    }
  });

  testWidgets('says what only joining shows after a block or a ban', (
    tester,
  ) async {
    Future<void> show(CommunityState state) async {
      final communities = TestCommunities(
        views: [communityIn(state)],
        preview: previewOf(),
      );
      await pumpPage(tester, signedIn(communities), page);
      expect(communities.previewsAsked, 1);
    }

    await show(const CommunityState.blocked(block: CommunityBlock.serverThere));
    expect(
      find.text('你不在里面了，是因为 other.test 不再和你的服务器来往。现在怎么样，要加入时才知道。'),
      findsOneWidget,
    );
    expect(canTap(tester, key('preview.enter')), isTrue);

    // The user's own server says so before it shows the community.
    await show(const CommunityState.blocked(block: CommunityBlock.serverHere));
    expect(find.text('你的服务器不和社群所在的服务器来往，所以看不到，也加入不了。'), findsOneWidget);
    expect(key('preview.blocked'), findsNothing);
    expect(key('preview.enter'), findsNothing);

    await show(const CommunityState.left());
    expect(key('preview.blocked'), findsNothing);
    expect(key('preview.banned'), findsNothing);
    expect(canTap(tester, key('preview.enter')), isTrue);

    await show(const CommunityState.banned(byOperator: false));
    expect(key('preview.banned'), findsOneWidget);
    expect(find.text('你被这个社群拉黑过。现在有没有解除，要加入时才知道。'), findsOneWidget);
    await tapOn(tester, key('preview.enter'));
    // Nobody has lifted it. The user can try as often as they like.
    expect(find.text('还是不能加入。多半还没有解除拉黑，也可能社群的加入方式改了。'), findsOneWidget);
    expect(key('preview.banned'), findsOneWidget);
    expect(canTap(tester, key('preview.enter')), isTrue);
  });

  testWidgets('joins nothing while the account can only be read', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(preview: previewOf(question: question)),
        phase: SessionPhase.readOnly,
      ),
      page,
    );
    expect(find.byType(StatusBanner), findsOneWidget);
    expect(canTap(tester, key('preview.enter')), isFalse);
    expect(tester.widget<TextField>(key('preview.answer')).enabled, isFalse);
  });

  testWidgets('says what the errors of the servers mean', (tester) async {
    late BuildContext context;
    await pumpPage(
      tester,
      signedIn(TestCommunities()),
      Builder(
        builder: (inner) {
          context = inner;
          return const SizedBox.shrink();
        },
      ),
    );
    String textOf(String code, {ErrorKind? kind, ErrorParams? params}) =>
        communityErrorText(
          context,
          UsirError(
            kind: kind ?? ErrorKind.forbidden,
            code: code,
            message: 'mock error for tests',
            params: params,
          ),
        );
    String limitOf(String? limit, [int? max]) => textOf(
      UsirErrorCodes.communityLimitExceeded,
      params: ErrorParams(limit: limit, max: max),
    );

    final texts = [
      textOf(UsirErrorCodes.communityNotFound),
      textOf(UsirErrorCodes.communityDissolved),
      textOf(UsirErrorCodes.communityRemoteUnreachable),
      textOf(UsirErrorCodes.governanceServerBlocked),
      textOf(UsirErrorCodes.governanceCommunityBlocked),
      textOf('M_FORBIDDEN'),
      limitOf('members'),
      limitOf('joined_communities'),
      limitOf('owned_communities'),
      limitOf(null),
    ];
    expect(texts.toSet(), hasLength(texts.length));
    expect(limitOf('members', 5000), contains('5,000 人'));
    expect(limitOf('joined_communities', 200), contains('200 个社群'));
    expect(limitOf('owned_communities', 10), contains('10 个社群'));
    // A limit that a newer server has.
    expect(limitOf('something_new', 3), limitOf(null));
    expect(
      textOf('M_LIMIT_EXCEEDED', kind: ErrorKind.rateLimited),
      isNot(contains('M_LIMIT_EXCEEDED')),
    );
  });
}
