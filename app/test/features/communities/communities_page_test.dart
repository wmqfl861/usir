// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/communities_page.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/community_row.dart';
import 'package:usir_app/features/communities/past_communities_page.dart';
import 'package:usir_app/features/directory/directory_search_page.dart';

import 'communities.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'communities_empty',
    opened: false,
    page: () => const CommunitiesPage(),
  );

  pageGolden(
    'communities',
    opened: false,
    core: demoCore,
    page: () => const CommunitiesPage(),
    size: const Size(360, 900),
  );

  pageGolden(
    'communities_loading',
    opened: false,
    core: () => signedIn(SilentCommunities()),
    page: () => const CommunitiesPage(),
  );

  pageGolden(
    'communities_read_only',
    opened: false,
    core: () => signedIn(
      TestCommunities(
        views: [
          communityIn(
            const CommunityState.member(),
            joinMode: JoinMode.open,
            unread: 3,
          ),
          communityIn(
            const CommunityState.blocked(block: CommunityBlock.serverThere),
            id: 'blocked',
            name: '摄影交流',
            since: const Duration(days: 1),
            wasIn: true,
          ),
          communityIn(
            const CommunityState.removed(byOperator: false),
            id: 'removed',
            name: '读书会',
            since: const Duration(days: 5),
            wasIn: true,
          ),
        ],
      ),
      phase: SessionPhase.readOnly,
    ),
    page: () => const CommunitiesPage(),
  );

  pageGolden(
    'communities_past',
    core: demoCore,
    page: () => const PastCommunitiesPage(),
  );

  pageGolden('communities_past_none', page: () => const PastCommunitiesPage());

  Finder row(String id) => key('community.$id');

  testWidgets('has the invitations first, and the past ones apart', (
    tester,
  ) async {
    final views = [
      communityIn(const CommunityState.member(), id: 'in'),
      communityIn(const CommunityState.applied(), id: 'applied'),
      communityIn(const CommunityState.left(), id: 'left', wasIn: true),
      communityIn(const CommunityState.invited(), id: 'invited'),
    ];
    await pumpPage(
      tester,
      signedIn(TestCommunities(views: views)),
      const CommunitiesPage(),
    );
    double top(String id) => tester.getTopLeft(row(id)).dy;
    expect(top('invited'), lessThan(top('in')));
    expect(top('in'), lessThan(top('applied')));
    expect(row('left'), findsNothing);

    await tapOn(tester, key('communities.past'));
    expect(find.byType(PastCommunitiesPage), findsOneWidget);
    expect(row('left'), findsOneWidget);
    expect(row('in'), findsNothing);
  });

  testWidgets('leads to the public communities', (tester) async {
    final core = demoCore();
    await pumpPage(tester, core, const CommunitiesPage());
    await tapOn(tester, key('communities.search'));
    expect(find.byType(DirectorySearchPage), findsOneWidget);
    expect(tester.testTextInput.isVisible, isTrue);
    await goBack(tester);

    await tapOn(tester, key('communities.category.games'));
    expect(
      core.directoryApi.queries.last,
      const DirectoryQuery(category: 'games'),
    );
    expect(tester.testTextInput.isVisible, isFalse);
  });

  testWidgets('has what happened last first among the past ones', (
    tester,
  ) async {
    CommunityView left(String id, {int? days}) => communityIn(
      const CommunityState.left(),
      id: id,
      since: days == null ? null : Duration(days: days),
      wasIn: true,
    );
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [
            left('long ago', days: 90),
            left('some time'),
            left('new', days: 1),
          ],
        ),
      ),
      const PastCommunitiesPage(),
    );
    double top(String id) => tester.getTopLeft(row(id)).dy;
    expect(top('new'), lessThan(top('long ago')));
    expect(top('long ago'), lessThan(top('some time')));
  });

  testWidgets('puts what did not work out aside after a week', (tester) async {
    const rejected = CommunityState.rejected();
    const undone = CommunityState.joinUndone();
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [
            communityIn(rejected, id: 'new', since: const Duration(days: 6)),
            communityIn(rejected, id: 'old', since: const Duration(days: 7)),
            communityIn(undone, id: 'undone', since: const Duration(days: 6)),
            communityIn(undone, id: 'older', since: const Duration(days: 8)),
            // Nobody knows since when.
            communityIn(rejected, id: 'some time'),
          ],
        ),
      ),
      const CommunitiesPage(),
    );
    expect(row('new'), findsOneWidget);
    expect(row('undone'), findsOneWidget);
    expect(row('some time'), findsOneWidget);
    await tapOn(tester, key('communities.past'));
    expect(row('old'), findsOneWidget);
    expect(row('older'), findsOneWidget);
  });

  testWidgets('says for a week that the user is out of a community', (
    tester,
  ) async {
    final states = {
      'removed': const CommunityState.removed(byOperator: false),
      'banned': const CommunityState.banned(byOperator: true),
      for (final block in CommunityBlock.values)
        block.name: CommunityState.blocked(block: block),
      'dissolved': CommunityState.dissolved(atMs: before(Duration.zero)),
      // They know.
      'left': const CommunityState.left(),
    };
    final views = [
      for (final (age, since) in [
        ('new', const Duration(days: 6)),
        ('old', const Duration(days: 7)),
        ('some time', null),
      ])
        for (final MapEntry(key: name, value: state) in states.entries)
          communityIn(state, id: '$age $name', since: since, wasIn: true),
    ];
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 3000);
    addTearDown(tester.view.reset);
    await pumpPage(
      tester,
      signedIn(TestCommunities(views: views)),
      const CommunitiesPage(),
    );
    final heading = tester.getTopLeft(find.text('不再是成员')).dy;
    final below = tester.getTopLeft(key('communities.past')).dy;
    for (final name in states.keys.where((name) => name != 'left')) {
      final place = tester.getTopLeft(row('new $name')).dy;
      expect(place, allOf(greaterThan(heading), lessThan(below)));
    }
    expect(find.byType(CommunityRow), findsNWidgets(states.length - 1));

    await withClock(
      Clock.fixed(pictureTime),
      () => tapOn(tester, key('communities.past')),
    );
    expect(row('new left'), findsOneWidget);
    for (final name in states.keys) {
      expect(row('old $name'), findsOneWidget);
      expect(row('some time $name'), findsOneWidget);
    }
    expect(find.byType(CommunityRow), findsNWidgets(2 * states.length + 1));
  });

  testWidgets('opens a community and follows what happens to it', (
    tester,
  ) async {
    final communities = TestCommunities(
      views: [communityIn(const CommunityState.member())],
    );
    await pumpPage(tester, signedIn(communities), const CommunitiesPage());
    expect(find.text('我的社群'), findsOneWidget);
    await tapOn(tester, row(hiking));
    expect(find.byType(CommunityPage), findsOneWidget);
    await goBack(tester);

    communities
        .community(hiking)!
        .out(const CommunityState.removed(byOperator: false));
    await settle(tester);
    expect(row(hiking), findsNothing);
    expect(find.text('我的社群'), findsNothing);
    expect(key('communities.past'), findsOneWidget);
  });

  testWidgets('warns of a device that nobody should have', (tester) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [
            communityIn(
              const CommunityState.member(),
              hints: const [CommunityHint.serviceDevice()],
            ),
          ],
        ),
      ),
      const CommunitiesPage(),
    );
    expect(find.text('服务器的服务账号有异常'), findsOneWidget);
    await tapOn(tester, row(hiking));
    expect(key('channels.serviceDevice'), findsOneWidget);
    await tapOn(tester, key('channels.profile'));
    expect(key('profile.serviceDevice'), findsOneWidget);
  });

  testWidgets('warns of accounts that are only in a channel', (tester) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [
            communityIn(
              const CommunityState.member(),
              hints: const [CommunityHint.outsiders(userIds: [])],
            ),
          ],
        ),
      ),
      const CommunitiesPage(),
    );
    await tapOn(tester, row(hiking));
    expect(key('channels.outsiders'), findsOneWidget);
    await tapOn(tester, key('channels.profile'));
    final notice = tester.widget<NoticeCard>(key('profile.outsiders'));
    // An ordinary member sees no account IDs.
    expect(notice.text, endsWith('请告诉群主或管理员，他们看得到是哪些账号。'));
  });

  testWidgets('says which communities are being closed', (tester) async {
    final communities = TestCommunities(
      views: [
        communityIn(const CommunityState.member()),
        communityIn(const CommunityState.member(), id: 'other'),
      ],
    );
    await pumpPage(tester, signedIn(communities), const CommunitiesPage());
    expect(find.text('社群正在关闭'), findsNothing);
    communities.inside.close(dissolvesAtMs: dissolution);
    await settle(tester);
    expect(
      find.descendant(of: row(hiking), matching: find.text('社群正在关闭')),
      findsOneWidget,
    );
    expect(find.text('社群正在关闭'), findsOneWidget);
    communities.inside.close(dissolvesAtMs: null);
    await settle(tester);
    expect(find.text('社群正在关闭'), findsNothing);
  });

  testWidgets('marks an open community, however long the line gets', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [
            communityIn(
              const CommunityState.member(),
              role: CommunityRole.admin,
              joinMode: JoinMode.open,
              unread: 1000,
              applications: 2,
              hints: const [CommunityHint.serverUnreachable()],
              access: const ChannelAccess.waiting(wait: ChannelWait.forAdmin()),
            ),
          ],
        ),
      ),
      const CommunitiesPage(),
    );
    final mark = find.textContaining('任何人可加入，内容不加密');
    expect(mark, findsOneWidget);
    expect(tester.widget<Text>(mark).overflow, isNull);
    expect(find.textContaining('管理员 · '), findsOneWidget);
    expect(find.text('2 个申请等你审核'), findsOneWidget);
    expect(find.text('社群的服务器连不上'), findsOneWidget);
    expect(find.text('正在等管理员交接频道'), findsOneWidget);
    expect(find.text('99+'), findsOneWidget);
  });
}
