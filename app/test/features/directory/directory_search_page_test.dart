// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/preview_page.dart';
import 'package:usir_app/features/directory/categories.dart';
import 'package:usir_app/features/directory/directory_search_page.dart';

import '../communities/communities.dart';

/// A directory that never answers.
class _Silent extends MockDirectoryApi {
  @override
  Future<List<DirectoryCategory>> categories() => Completer<Never>().future;

  @override
  Future<DirectoryPage> search({required DirectoryQuery query}) =>
      Completer<Never>().future;
}

/// [count] communities in the directory, the largest first.
List<DirectoryCard> _cards(int count) => [
  for (var i = 0; i < count; i++)
    DirectoryCard(
      communityId: 'listed-$i',
      serverName: elsewhere,
      name: '第 $i 个',
      category: 'outdoors',
      tags: const ['爬山'],
      lang: 'zh-Hans',
      joinMode: JoinMode.approval,
      memberCount: 1000 - i,
      updatedAtMs: 0,
    ),
];

const _outdoors = DirectoryCategory(
  key: 'outdoors',
  names: [
    CategoryName(lang: 'zh-Hans', name: '户外'),
    CategoryName(lang: 'en', name: 'Outdoors'),
  ],
);

void main() {
  setUpGoldens();

  const page = DirectorySearchPage();
  final field = key('directory.field');
  Finder card(int number) => key('directory.card.listed-$number');

  MockUsirApp having(
    MockDirectoryApi directory, {
    TestCommunities? communities,
  }) => MockUsirApp(
    session: const SessionState(phase: SessionPhase.signedIn, userId: me),
    directory: directory,
    communities: communities ?? TestCommunities(),
  );

  Future<void> scrollTo(WidgetTester tester, Finder target) =>
      tester.scrollUntilVisible(
        target,
        400,
        scrollable: find.byType(Scrollable).first,
        maxScrolls: 100,
      );

  pageGolden(
    'directory',
    core: demoCore,
    page: () => page,
    size: const Size(360, 1000),
  );
  pageGolden(
    'directory_category',
    core: demoCore,
    page: () => const DirectorySearchPage(category: 'games'),
  );
  pageGolden(
    'directory_tag',
    core: demoCore,
    page: () => const DirectorySearchPage(tag: '新手友好'),
  );
  pageGolden(
    'directory_none',
    core: demoCore,
    page: () => page,
    act: (tester) async {
      await typeInto(tester, field, '潜水');
      await tapOn(tester, key('directory.search'));
    },
  );
  pageGolden(
    'directory_typed',
    core: demoCore,
    page: () => page,
    act: (tester) => typeInto(tester, field, '爬山'),
  );
  pageGolden(
    'directory_link',
    core: demoCore,
    page: () => page,
    act: (tester) => typeInto(tester, field, 'https://usir.example/c#…'),
  );
  pageGolden(
    'directory_unavailable',
    core: () => having(MockDirectoryApi(available: false)),
    page: () => page,
  );
  pageGolden(
    'directory_loading',
    core: () => having(_Silent()),
    page: () => page,
  );
  // The server of the account does not show most of them.
  pageGolden(
    'directory_not_finished',
    core: () => having(
      MockDirectoryApi(
        cards: _cards(8),
        pageSize: 1,
        leftOut: {for (var i = 1; i < 8; i++) 'listed-$i'},
      ),
    ),
    page: () => page,
  );

  testWidgets('searches once the user says so', (tester) async {
    final directory = MockDirectoryApi(cards: _cards(3));
    await pumpPage(tester, having(directory), page);
    expect(card(2), findsOneWidget);

    await typeInto(tester, field, ' 第 2 个 ');
    expect(directory.queries, hasLength(1));
    expect(card(2), findsNothing);
    await tapOn(tester, key('directory.search'));
    expect(directory.queries.last, const DirectoryQuery(text: '第 2 个'));
    expect(card(2), findsOneWidget);
    expect(card(1), findsNothing);

    // The key of the keyboard does the same.
    await typeInto(tester, field, '第 1');
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await settle(tester);
    expect(directory.queries.last, const DirectoryQuery(text: '第 1'));

    // Without words it has all of them again.
    await tapOn(tester, key('directory.clear'));
    expect(directory.queries.last, const DirectoryQuery());
    expect(card(2), findsOneWidget);
  });

  testWidgets('narrows the search by interest', (tester) async {
    final core = demoCore();
    await pumpPage(tester, core, page);
    await typeInto(tester, field, '新手');
    await tapOn(tester, key('directory.search'));
    await tapOn(tester, key('directory.category.music'));
    final queries = core.directoryApi.queries;
    expect(queries.last, const DirectoryQuery(text: '新手', category: 'music'));
    expect(find.text('吉他新手村'), findsOneWidget);
    expect(find.text('周末爬山'), findsNothing);
    await tapOn(tester, key('directory.all'));
    expect(queries.last, const DirectoryQuery(text: '新手'));
    // The same once more asks nobody.
    final asked = queries.length;
    await tapOn(tester, key('directory.all'));
    expect(queries, hasLength(asked));
  });

  testWidgets('has the chosen interest in view', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = phone;
    addTearDown(tester.view.reset);
    // The last one, far to the right.
    await pumpPage(
      tester,
      demoCore(),
      const DirectorySearchPage(category: 'local'),
    );
    final chosen = key('directory.category.local');
    expect(chosen.hitTestable(), findsOneWidget);
    expect(tester.getRect(chosen).right, lessThanOrEqualTo(phone.width));
    expect(key('directory.all').hitTestable(), findsNothing);
  });

  testWidgets('looks for a tag until the user takes it away', (tester) async {
    final core = demoCore();
    await pumpPage(tester, core, const DirectorySearchPage(tag: '桌游'));
    expect(core.directoryApi.queries.single, const DirectoryQuery(tag: '桌游'));
    expect(find.text('标签：桌游'), findsOneWidget);
    await tapOn(tester, key('directory.tag'));
    expect(core.directoryApi.queries.last, const DirectoryQuery());
    expect(key('directory.tag'), findsNothing);
  });

  testWidgets('gets more as the user scrolls', (tester) async {
    final directory = MockDirectoryApi(cards: _cards(45));
    await pumpPage(tester, having(directory), page);
    expect(directory.queries, hasLength(1));
    await scrollTo(tester, card(44));
    expect(directory.queries, hasLength(3));
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -600));
    await settle(tester);
    // There is no more to ask for.
    expect(directory.queries, hasLength(3));
  });

  testWidgets('keeps what it found when the rest does not come', (
    tester,
  ) async {
    final directory = MockDirectoryApi(cards: _cards(30));
    await pumpPage(tester, having(directory), page);
    directory.searchError = MockDirectoryApi.rateLimited;
    await scrollTo(tester, key('directory.retry'));
    expect(card(19), findsOneWidget);
    expect(find.textContaining('太频繁'), findsOneWidget);

    directory.searchError = null;
    await tapOn(tester, key('directory.retry'));
    await scrollTo(tester, card(29));
    expect(key('directory.retry'), findsNothing);
  });

  testWidgets('tries again when nothing came', (tester) async {
    final directory = MockDirectoryApi(cards: _cards(1), available: false);
    await pumpPage(tester, having(directory), page);
    expect(find.textContaining('现在用不了社群目录'), findsOneWidget);
    directory.available = true;
    await tapOn(tester, key('page.retry'));
    expect(card(0), findsOneWidget);
  });

  testWidgets('does not look for ever among what the server leaves out', (
    tester,
  ) async {
    final directory = MockDirectoryApi(
      cards: _cards(8),
      pageSize: 1,
      leftOut: {for (var i = 0; i < 7; i++) 'listed-$i'},
    );
    await pumpPage(tester, having(directory), page);
    expect(directory.queries, hasLength(5));
    expect(find.text('还没有找完'), findsOneWidget);
    await tapOn(tester, key('directory.goOn'));
    expect(card(7), findsOneWidget);
    expect(directory.queries, hasLength(8));
    expect(key('directory.goOn'), findsNothing);
  });

  testWidgets('never sends a link to the directory', (tester) async {
    final directory = MockDirectoryApi();
    const link = 'https://usir.example/c#other.test/!secret';
    final core = having(directory)
      ..links[link] = const LinkTarget.community(
        communityId: hiking,
        serverName: elsewhere,
        askFirst: true,
      );
    await pumpPage(tester, core, page);
    for (final text in [
      link,
      'usir://c#other.test/!secret',
      // Copied without its beginning.
      'usir.example/c#other.test/!secret',
      'USIR.EXAMPLE/u#@ada:other.test/key',
    ]) {
      await typeInto(tester, field, text);
      expect(key('directory.search'), findsNothing, reason: text);
      expect(key('directory.open'), findsOneWidget, reason: text);
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await settle(tester);
      if (text == link) {
        expect(find.byType(CommunityPreviewPage), findsOneWidget);
        await goBack(tester);
      } else {
        await tapOn(tester, key('dialog.ok'));
      }
    }
    expect(directory.queries, hasLength(1));
    expect(directory.queries.single, const DirectoryQuery());
  });

  testWidgets('does not search for more than the directory takes', (
    tester,
  ) async {
    final directory = MockDirectoryApi();
    await pumpPage(tester, having(directory), page);
    await typeInto(tester, field, '山' * 101);
    expect(key('directory.tooLong'), findsOneWidget);
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await settle(tester);
    expect(directory.queries, hasLength(1));
    await typeInto(tester, field, '山' * 100);
    await tapOn(tester, key('directory.search'));
    expect(directory.queries, hasLength(2));
  });

  testWidgets('opens a community, and its tags lead on', (tester) async {
    final core = demoCore();
    await pumpPage(tester, core, page);
    await typeInto(tester, field, '桌游开团');
    await tapOn(tester, key('directory.search'));
    await tapOn(tester, find.text('桌游开团').last);
    expect(find.byType(CommunityPreviewPage), findsOneWidget);
    // Nothing to agree to first, and what the directory says is there.
    expect(key('preview.goOn'), findsNothing);
    expect(find.text('找人、约时间、报名。'), findsOneWidget);
    await tapOn(tester, key('preview.tag.桌游'));
    expect(core.directoryApi.queries.last, const DirectoryQuery(tag: '桌游'));
    await goBack(tester);
    expect(find.byType(CommunityPreviewPage), findsOneWidget);
  });

  testWidgets('says which communities anybody can join and read', (
    tester,
  ) async {
    final open = _cards(1).single;
    await pumpPage(
      tester,
      having(
        MockDirectoryApi(
          cards: [
            DirectoryCard(
              communityId: open.communityId,
              serverName: open.serverName,
              name: '很长很长的名字' * 8,
              category: open.category,
              tags: open.tags,
              lang: open.lang,
              joinMode: JoinMode.open,
              memberCount: open.memberCount,
              updatedAtMs: open.updatedAtMs,
            ),
          ],
        ),
      ),
      page,
    );
    // However long the name is.
    final mark = find.textContaining('任何人可加入，内容不加密');
    expect(mark, findsOneWidget);
    expect(tester.widget<Text>(mark).overflow, isNull);
  });

  testWidgets('knows the communities that the user is in', (tester) async {
    final communities = TestCommunities(
      views: [
        communityIn(const CommunityState.member(), id: 'listed-0'),
        communityIn(const CommunityState.applied(), id: 'listed-1'),
      ],
    );
    await pumpPage(
      tester,
      having(MockDirectoryApi(cards: _cards(3)), communities: communities),
      page,
    );
    expect(find.text('已加入'), findsOneWidget);
    expect(find.text('已申请，等管理员审核'), findsOneWidget);
    await tapOn(tester, card(0));
    expect(find.byType(CommunityPage), findsOneWidget);
    await goBack(tester);
    await tapOn(tester, card(1));
    expect(find.byType(CommunityPreviewPage), findsOneWidget);
    expect(key('preview.open'), findsOneWidget);
  });

  testWidgets('gets the interests once the phone is connected', (tester) async {
    final directory = MockDirectoryApi(categoryList: const [_outdoors]);
    final core = having(directory)..connectionNow.value = Connection.noNetwork;
    await pumpPage(tester, core, page);
    expect(key('directory.category.outdoors'), findsNothing);
    core.connectionNow.value = Connection.connected;
    await settle(tester);
    expect(key('directory.category.outdoors'), findsOneWidget);
  });

  testWidgets('has the names of the interests in the language of the app', (
    tester,
  ) async {
    late BuildContext context;
    Future<void> show(Locale locale) => tester.pumpWidget(
      Localizations(
        locale: locale,
        delegates: const [DefaultWidgetsLocalizations.delegate],
        child: Builder(
          builder: (inner) {
            context = inner;
            return const SizedBox.shrink();
          },
        ),
      ),
    );
    await show(const Locale('zh'));
    expect(categoryName(context, _outdoors), '户外');
    await show(const Locale('en'));
    expect(categoryName(context, _outdoors), 'Outdoors');
    // Neither of them.
    const other = DirectoryCategory(
      key: 'other',
      names: [CategoryName(lang: 'fr', name: 'Autres')],
    );
    expect(categoryName(context, other), 'Autres');
    expect(
      categoryName(context, const DirectoryCategory(key: 'none', names: [])),
      'none',
    );
  });
}
