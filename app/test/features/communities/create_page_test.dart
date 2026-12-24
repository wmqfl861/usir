// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/communities/communities_page.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/create_page.dart';
import 'package:usir_app/features/communities/retention.dart';

import 'communities.dart';

void main() {
  setUpGoldens();

  const page = CreateCommunityPage();
  final name = key('create.name');
  final description = key('create.description');
  final next = key('create.next');
  final create = key('create.now');
  Finder mode(JoinMode mode) => key('create.mode.${mode.name}');

  /// Goes to the second step.
  Future<void> toModes(WidgetTester tester, {String called = '周末爬山'}) async {
    await typeInto(tester, name, called);
    await tapOn(tester, next);
  }

  /// Goes to the last step.
  Future<void> toEnd(
    WidgetTester tester, {
    JoinMode choice = JoinMode.approval,
  }) async {
    await toModes(tester);
    await tapOn(tester, mode(choice));
    await tapOn(tester, next);
  }

  /// [count] communities with the user in them.
  List<CommunityView> own(
    int count, {
    CommunityRole role = CommunityRole.owner,
    CommunityState state = const CommunityState.member(),
  }) => [
    for (var i = 0; i < count; i++)
      communityIn(state, id: 'own-$i', role: role),
  ];

  pageGolden(
    'create_name',
    page: () => page,
    core: () => signedIn(TestCommunities()),
  );
  pageGolden(
    'create_too_long',
    page: () => page,
    core: () => signedIn(TestCommunities()),
    act: (tester) => typeInto(tester, name, '爬山' * 33),
  );
  pageGolden(
    'create_full',
    page: () => page,
    core: () => signedIn(TestCommunities(views: own(10))),
  );
  pageGolden(
    'create_mode',
    page: () => page,
    core: () => signedIn(TestCommunities()),
    act: (tester) async {
      await toModes(tester);
      await tapOn(tester, mode(JoinMode.approval));
    },
  );
  pageGolden(
    'create_retention',
    page: () => page,
    core: () => signedIn(TestCommunities()),
    act: toEnd,
    size: const Size(360, 860),
  );
  pageGolden(
    'create_no_answer',
    page: () => page,
    core: () => signedIn(TestCommunities()..createError = offline),
    act: (tester) async {
      await toEnd(tester, choice: JoinMode.open);
      await tapOn(tester, create);
    },
    size: const Size(360, 1000),
  );

  testWidgets('creates what the user said, and opens it', (tester) async {
    final communities = TestCommunities();
    await pumpPage(tester, signedIn(communities), page);
    expect(canTap(tester, next), isFalse);
    await typeInto(tester, name, '  周末爬山 ');
    await typeInto(tester, description, ' 每个周末走一条线。\n');
    await tapOn(tester, next);
    expect(canTap(tester, next), isFalse);
    await tapOn(tester, mode(JoinMode.invite));
    await tapOn(tester, next);
    expect(find.text('仅限邀请 · 端到端加密'), findsOneWidget);
    expect(find.text('usir.test'), findsOneWidget);
    await tapOn(tester, key('retention.180'));
    await tapOn(tester, create);

    expect(
      communities.asked.single,
      const NewCommunity(
        name: '周末爬山',
        description: '每个周末走一条线。',
        joinMode: JoinMode.invite,
        retentionDays: 180,
      ),
    );
    expect(find.byType(CommunityPage), findsOneWidget);
    expect(find.text('社群建好了'), findsOneWidget);
    // The steps are gone.
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('sends no description when there is none', (tester) async {
    final communities = TestCommunities();
    await pumpPage(tester, signedIn(communities), page);
    await toEnd(tester);
    await tapOn(tester, create);
    expect(communities.asked.single.description, isNull);
    // What the page showed, although it is the server's default.
    expect(communities.asked.single.retentionDays, 90);
  });

  testWidgets('loses nothing when the user goes back', (tester) async {
    final communities = TestCommunities();
    await pumpPage(tester, signedIn(communities), page);
    await toEnd(tester);
    await tapOn(tester, key('retention.30'));
    await goBack(tester);
    await goBack(tester);
    await typeInto(tester, name, '周末徒步');
    await tapOn(tester, next);
    await tapOn(tester, next);
    await tapOn(tester, create);
    expect(
      communities.asked.single,
      const NewCommunity(
        name: '周末徒步',
        joinMode: JoinMode.approval,
        retentionDays: 30,
      ),
    );
  });

  testWidgets('takes what the servers take, and no more', (tester) async {
    await pumpPage(tester, signedIn(TestCommunities()), page);
    // Characters beyond the first plane count once.
    await typeInto(tester, name, '🏔' * 64);
    expect(canTap(tester, next), isTrue);
    await typeInto(tester, name, '🏔' * 65);
    expect(canTap(tester, next), isFalse);
    expect(find.text('最多 64 个字'), findsOneWidget);
    await typeInto(tester, name, '周末爬山');
    await typeInto(tester, description, '山' * 1000);
    expect(canTap(tester, next), isTrue);
    await typeInto(tester, description, '山' * 1001);
    expect(canTap(tester, next), isFalse);
    expect(find.text('最多 1,000 个字'), findsOneWidget);
  });

  testWidgets('says beforehand when the account can have no more', (
    tester,
  ) async {
    Future<void> show(List<CommunityView> views, ServerLimits limits) =>
        pumpPage(
          tester,
          signedIn(
            TestCommunities(views: views),
            server: MockServer(name: 'usir.test', limits: limits),
          ),
          page,
        );
    const limits = ServerLimits(ownedCommunities: 2, joinedCommunities: 3);
    await show(own(2), limits);
    expect(find.textContaining('最多建立 2 个社群'), findsOneWidget);
    expect(name, findsNothing);
    await show(own(3, role: CommunityRole.admin), limits);
    expect(find.textContaining('最多同时加入 3 个社群'), findsOneWidget);
    // What the user is no longer in does not count.
    await show(own(3, state: const CommunityState.dissolved(atMs: 0)), limits);
    expect(name, findsOneWidget);
    // Nor does it matter while the server says nothing.
    await show(own(3), const ServerLimits());
    expect(name, findsOneWidget);
  });

  testWidgets('says which limit the server has', (tester) async {
    final communities = TestCommunities()
      ..createError = MockCommunityErrors.overLimit('owned_communities', 1);
    await pumpPage(tester, signedIn(communities), page);
    await toEnd(tester);
    await tapOn(tester, create);
    expect(find.text('你的账号最多建立 1 个社群，已经到了上限。'), findsOneWidget);
    expect(find.byType(CommunityPage), findsNothing);
  });

  testWidgets('says how to try again when nothing came back', (tester) async {
    final communities = TestCommunities()..createError = offline;
    await pumpPage(tester, signedIn(communities), page);
    await toEnd(tester);
    await tapOn(tester, create);
    expect(find.textContaining('再试一次，不会多建一个'), findsOneWidget);
    communities.createError = null;
    await tapOn(tester, create);
    expect(find.byType(CommunityPage), findsOneWidget);
    expect(communities.asked, hasLength(2));
  });

  testWidgets('leaves the retention to a server that says nothing', (
    tester,
  ) async {
    final communities = TestCommunities();
    await pumpPage(
      tester,
      signedIn(
        communities,
        server: MockServer(
          name: 'usir.test',
          retention: const ServerRetention(),
        ),
      ),
      page,
    );
    await toEnd(tester);
    expect(find.textContaining('先按服务器的默认值来'), findsOneWidget);
    expect(find.byType(RetentionChoice), findsNothing);
    await tapOn(tester, create);
    expect(communities.asked.single.retentionDays, isNull);
  });

  testWidgets('lets an account without a name choose one, and goes on', (
    tester,
  ) async {
    final communities = TestCommunities();
    await pumpPage(tester, signedIn(communities, ownName: null), page);
    await toEnd(tester);
    await tapOn(tester, key('nameless.choose'));
    await typeInto(tester, key('name.field'), '小雨');
    await tapOn(tester, key('name.save'));
    expect(key('nameless'), findsNothing);
    await tapOn(tester, create);
    expect(communities.asked.single.name, '周末爬山');
  });

  testWidgets('creates nothing on a phone that only reads', (tester) async {
    final core = signedIn(TestCommunities());
    await pumpPage(tester, core, page);
    await toEnd(tester);
    core.session.value = const SessionState(
      phase: SessionPhase.readOnly,
      userId: me,
    );
    await settle(tester);
    await tester.scrollUntilVisible(
      create,
      200,
      scrollable: find.byType(Scrollable).first,
    );
    expect(canTap(tester, create), isFalse);
    expect(find.textContaining('现在只能查看'), findsOneWidget);
  });

  testWidgets('starts from the Communities tab', (tester) async {
    MockUsirApp core(SessionPhase phase) =>
        signedIn(TestCommunities(), phase: phase);
    const tab = CommunitiesPage();
    await pumpPage(tester, core(SessionPhase.signedIn), tab);
    await tapOn(tester, key('communities.create'));
    expect(find.byType(CreateCommunityPage), findsOneWidget);
    await goBack(tester);
    await tapOn(tester, key('communities.createFirst'));
    expect(find.byType(CreateCommunityPage), findsOneWidget);

    await pumpPage(tester, core(SessionPhase.readOnly), tab);
    final button = tester.widget<IconButton>(key('communities.create'));
    expect(button.onPressed, isNull);
    expect(key('communities.createFirst'), findsNothing);
  });

  test('offers the usual numbers of days that the server allows', () {
    List<int> of(int? min, int? max, {int? standard, int? current}) =>
        retentionChoices(
          ServerRetention(
            communityDaysMin: min,
            communityDaysMax: max,
            communityDaysDefault: standard,
          ),
          current: current,
        );
    expect(of(7, 365, standard: 90), [7, 30, 90, 180, 365]);
    expect(of(1, 100, standard: 60, current: 45), [7, 30, 45, 60, 90, 100]);
    expect(of(1, 5, standard: 3), [1, 3, 5]);
    expect(of(14, 14), [14]);
    expect(of(null, 30, standard: 20), [20]);
    expect(of(null, null, current: 90), [90]);
    expect(of(null, null), isEmpty);
  });
}
