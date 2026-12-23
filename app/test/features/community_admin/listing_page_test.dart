// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_directory.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/community_admin/listing_page.dart';
import 'package:usir_app/features/directory/categories.dart';

import 'people.dart';

const _never = DirectoryListing(listed: false, tags: []);
const _listed = DirectoryListing(
  listed: true,
  category: 'outdoors',
  tags: ['爬山', '新手友好'],
  lang: 'zh-Hans',
);

/// [hiking], which belongs to the user and is in the directory as [listing]
/// says.
TestCommunities _owned(DirectoryListing listing) {
  final view = managed(role: CommunityRole.owner);
  return TestCommunities(
    views: [
      MockCommunity.copyView(
        view,
        settings: MockCommunity.copySettings(
          view.settings!,
          listing: () => listing,
        ),
      ),
    ],
  );
}

MockUsirApp _core(
  TestCommunities communities, {
  List<DirectoryCategory> categories = demoCategories,
  SessionPhase phase = SessionPhase.signedIn,
}) => signedIn(
  communities,
  phase: phase,
  directory: MockDirectoryApi(
    categoryList: categories,
    available: categories.isNotEmpty,
  ),
);

ListingPage _page(TestCommunities communities) =>
    ListingPage(community: communities.inside.current);

/// The tags that the page shows.
List<String> _tags(WidgetTester tester) => [
  for (final chip in tester.widgetList<TagChip>(find.byType(TagChip)))
    chip.label,
];

/// The interest that is chosen.
String? _category(WidgetTester tester) => tester
    .widgetList<DirectoryChip>(find.byType(DirectoryChip))
    .where((chip) => chip.selected ?? false)
    .firstOrNull
    ?.label;

final _list = key('setting.list');
final _unlist = key('setting.unlist');
final _field = key('listing.field');

/// Writes a tag and takes it with the button of the keyboard.
Future<void> _add(WidgetTester tester, String tag) async {
  await typeInto(tester, _field, tag);
  await tester.testTextInput.receiveAction(TextInputAction.done);
  await settle(tester);
}

/// Opens the page about [communities], all of which fits in the window.
Future<void> _open(
  WidgetTester tester,
  TestCommunities communities, {
  List<DirectoryCategory> categories = demoCategories,
  SessionPhase phase = SessionPhase.signedIn,
}) {
  tester.view
    ..devicePixelRatio = 1
    ..physicalSize = const Size(800, 1600);
  addTearDown(tester.view.reset);
  return pumpPage(
    tester,
    _core(communities, categories: categories, phase: phase),
    _page(communities),
  );
}

void main() {
  setUpGoldens();

  pageGolden(
    'listing',
    page: () => _page(_owned(_listed)),
    core: () => _core(_owned(_listed)),
  );
  pageGolden(
    'listing_new',
    page: () => _page(_owned(_never)),
    core: () => _core(_owned(_never)),
    act: (tester) async {
      await tapOn(tester, key('listing.category.outdoors'));
      await _add(tester, '爬山');
      await typeInto(tester, _field, '爬山');
    },
  );
  pageGolden(
    'listing_offline',
    page: () => _page(_owned(_never)),
    core: () => _core(_owned(_never), categories: const []),
  );

  testWidgets('puts the community into the directory', (tester) async {
    final communities = _owned(_never);
    await _open(tester, communities);
    expect(_unlist, findsNothing);
    expect(canTap(tester, _list), isFalse);
    await tapOn(tester, key('listing.category.outdoors'));
    expect(_category(tester), '户外');
    expect(canTap(tester, _list), isFalse);
    await _add(tester, '爬山');
    expect(canTap(tester, _list), isTrue);
    await tapOn(tester, _list);
    expect(communities.inside.changes, const [
      // The language is that of the app until the owner chooses another.
      CommunityChange.list(category: 'outdoors', tags: ['爬山'], lang: 'zh-Hans'),
    ]);
    expect(find.text('已上架，过一会儿就搜得到'), findsOneWidget);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('takes tags with the keyboard, the button and as they stand', (
    tester,
  ) async {
    final communities = _owned(_never);
    await _open(tester, communities);
    await tapOn(tester, key('listing.category.music'));
    // People may write the sign themselves.
    await _add(tester, ' ＃爬山 ');
    await typeInto(tester, _field, '#Hiking');
    await tapOn(tester, key('listing.addTag'));
    expect(_tags(tester), ['#爬山', '#Hiking']);
    await typeInto(tester, _field, '露营');
    await tapOn(tester, _list);
    expect(communities.inside.changes, const [
      CommunityChange.list(
        category: 'music',
        tags: ['爬山', 'Hiking', '露营'],
        lang: 'zh-Hans',
      ),
    ]);
  });

  testWidgets('takes no tag twice, none that is too long, and five at most', (
    tester,
  ) async {
    final communities = _owned(_never);
    await _open(tester, communities);
    await tapOn(tester, key('listing.category.music'));
    await _add(tester, 'Hiking');
    await _add(tester, 'hiking');
    expect(_tags(tester), ['#Hiking']);
    expect(find.text('这个标签已经有了'), findsOneWidget);
    expect(canTap(tester, _list), isFalse);
    await _add(tester, '山' * 33);
    expect(find.text('最多 32 个字'), findsOneWidget);
    expect(_tags(tester), ['#Hiking']);
    expect(canTap(tester, _list), isFalse);
    for (final tag in ['二', '三', '四', '五']) {
      await _add(tester, tag);
    }
    expect(_field, findsNothing);
    expect(canTap(tester, _list), isTrue);
    await tapOn(tester, key('listing.tag.三'));
    expect(_tags(tester), ['#Hiking', '#二', '#四', '#五']);
    expect(_field, findsOneWidget);
  });

  testWidgets('changes what is there', (tester) async {
    final communities = _owned(_listed);
    await _open(tester, communities);
    expect(_category(tester), '户外');
    expect(_tags(tester), ['#爬山', '#新手友好']);
    expect(find.text('中文（简体）'), findsOneWidget);
    expect(find.text('保存'), findsOneWidget);
    expect(canTap(tester, _list), isFalse);

    await tapOn(tester, key('listing.language'));
    await tapOn(tester, find.text('英语'));
    expect(canTap(tester, _list), isTrue);
    await tapOn(tester, key('listing.language'));
    await tapOn(tester, find.text('中文（简体）').last);
    expect(canTap(tester, _list), isFalse);

    await tapOn(tester, key('listing.tag.新手友好'));
    await tapOn(tester, _list);
    expect(communities.inside.changes, const [
      CommunityChange.list(category: 'outdoors', tags: ['爬山'], lang: 'zh-Hans'),
    ]);
    expect(find.text('已保存'), findsOneWidget);
  });

  testWidgets('keeps a language that the app does not know', (tester) async {
    final communities = _owned(
      const DirectoryListing(
        listed: true,
        category: 'outdoors',
        tags: ['camping'],
        lang: 'mi-NZ',
      ),
    );
    await _open(tester, communities);
    expect(find.text('mi-NZ'), findsOneWidget);
    await _add(tester, 'hiking');
    await tapOn(tester, _list);
    expect(communities.inside.changes, const [
      CommunityChange.list(
        category: 'outdoors',
        tags: ['camping', 'hiking'],
        lang: 'mi-NZ',
      ),
    ]);
  });

  testWidgets('takes the community out only after a question', (tester) async {
    final communities = _owned(_listed);
    await _open(tester, communities);
    await tapOn(tester, _unlist);
    expect(find.text('从社群目录里下架？'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(communities.inside.changes, isEmpty);
    await tapOn(tester, _unlist);
    await tapOn(tester, agree);
    expect(communities.inside.changes, const [CommunityChange.unlist()]);
    expect(find.text('已下架'), findsOneWidget);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('remembers what a community said before it was taken out', (
    tester,
  ) async {
    final communities = _owned(
      DirectoryListing(
        listed: false,
        category: _listed.category,
        tags: _listed.tags,
        lang: _listed.lang,
      ),
    );
    await _open(tester, communities);
    expect(_tags(tester), ['#爬山', '#新手友好']);
    expect(_unlist, findsNothing);
    await tapOn(tester, _list);
    final listing = communities.inside.current.settings!.listing!;
    expect(listing.listed, isTrue);
    expect(listing.tags, _listed.tags);
  });

  testWidgets('waits for the interests, and keeps the one that is there', (
    tester,
  ) async {
    final communities = _owned(_listed);
    await _open(tester, communities, categories: const []);
    expect(find.textContaining('还没有取到兴趣分类'), findsOneWidget);
    await _add(tester, '露营');
    await tapOn(tester, _list);
    expect(communities.inside.current.settings!.listing!.category, 'outdoors');
  });

  testWidgets('wants another interest when the directory has given it up', (
    tester,
  ) async {
    final communities = _owned(_listed);
    await _open(tester, communities, categories: demoCategories.sublist(1));
    await _add(tester, '露营');
    expect(_category(tester), isNull);
    expect(canTap(tester, _list), isFalse);
    await tapOn(tester, key('listing.category.local'));
    expect(canTap(tester, _list), isTrue);
  });

  testWidgets('says why the server rejected it after all', (tester) async {
    final communities = _owned(_listed);
    communities.inside.confirmsChanges = false;
    await _open(tester, communities);
    await _add(tester, '露营');
    await tapOn(tester, _list);
    expect(find.textContaining('它还没有确认'), findsOneWidget);
    communities.inside.rejectUnconfirmed(RejectReason.unsupportedChange);
    await settle(tester);
    expect(find.text('目录里的资料没有改成'), findsOneWidget);
  });

  testWidgets('cannot be changed while the account is read only', (
    tester,
  ) async {
    final communities = _owned(_listed);
    await _open(tester, communities, phase: SessionPhase.readOnly);
    await tapOn(tester, key('listing.tag.爬山'));
    await tapOn(tester, key('listing.language'));
    expect(_tags(tester), ['#爬山', '#新手友好']);
    expect(find.text('英语'), findsNothing);
    expect(tester.widget<TextField>(_field).enabled, isFalse);
    expect(canTap(tester, _list), isFalse);
    expect(canTap(tester, _unlist), isFalse);
  });

  testWidgets('is nothing for a community that only invited people join', (
    tester,
  ) async {
    final communities = _owned(_listed);
    await _open(tester, communities);
    await communities.inside.change(
      change: const CommunityChange.joinMode(joinMode: JoinMode.invite),
    );
    await settle(tester);
    expect(keyStarting('setting.'), findsNothing);
    expect(keyStarting('listing.'), findsNothing);
  });
}
