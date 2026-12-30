// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_directory.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/operator_contact.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/community_admin/listing_answer.dart';
import 'package:usir_app/features/community_admin/listing_page.dart';
import 'package:usir_app/features/directory/categories.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

import '../../support/fake_system.dart';
import 'people.dart';

const _official = UsirConstants.officialServerName;

const _never = DirectoryListing(listed: false, tags: []);
const _listed = DirectoryListing(
  listed: true,
  category: 'outdoors',
  tags: ['爬山', '新手友好'],
  lang: 'zh-Hans',
);

/// [hiking] on [server], which belongs to the user and is in the directory as
/// [listing] says.
TestCommunities _owned(DirectoryListing listing, {String server = elsewhere}) {
  final view = managed(server: server, role: CommunityRole.owner);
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

/// [_owned] in the directory, which has given [answer].
TestCommunities _answered(
  ListingState answer, {
  DirectoryListing listing = _listed,
  Duration? since,
  String server = elsewhere,
  String? directory,
  ListingRemoval? removal,
}) => _owned(listing, server: server)
  ..inside.directoryAnswer = ListingStatus(
    state: answer,
    sinceMs: since == null ? null : before(since),
    removal: removal,
    directory: directory,
  );

const _removed = ListingState.refused(reason: ListingRefusal.communityRemoved);

/// What the operator of a directory may write, with a line break.
const _words = '名字和头像用的是市登山协会的，加入的人都以为是协会办的。\n换成你们自己的，再请我们看一次。';

/// [_owned], which the operator of [directory] removed two days ago.
TestCommunities _takenOff({
  ReportReason? reason,
  String? message,
  String server = elsewhere,
  String directory = 'directory.example.org',
  DirectoryListing listing = _listed,
}) => _answered(
  _removed,
  server: server,
  listing: listing,
  since: const Duration(days: 1),
  directory: directory,
  removal: ListingRemoval(
    removedAtMs: before(const Duration(days: 2)),
    reason: reason,
    message: message,
  ),
);

/// What the page says about the answer of the directory; null for nothing.
({String? title, String text})? _answer(WidgetTester tester) {
  final notice = tester.widgetList<NoticeCard>(key('listing.answer'));
  return notice.isEmpty
      ? null
      : (title: notice.single.title, text: notice.single.text);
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

  TestCommunities takenOff() =>
      _takenOff(reason: ReportReason.impersonation, message: _words);
  pageGolden(
    'listing_refused',
    size: Size(phone.width, 1000),
    page: () => _page(takenOff()),
    core: () => _core(takenOff()),
  );
  pageGolden(
    'listing_unreachable',
    page: () => _page(
      _answered(
        const ListingState.unreachable(),
        since: const Duration(minutes: 20),
      ),
    ),
    core: () => _core(
      _answered(
        const ListingState.unreachable(),
        since: const Duration(minutes: 20),
      ),
    ),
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
    expect(find.text('已上架'), findsOneWidget);
    // The page stays, for what the directory says.
    expect(belowPage, findsNothing);
    expect(canTap(tester, _list), isFalse);
    expect(_unlist, findsOneWidget);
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

    await tapOn(tester, key('listing.category.local'));
    expect(canTap(tester, _list), isTrue);
    await tapOn(tester, key('listing.category.outdoors'));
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

  group('the answer of the directory', () {
    for (final (state, title, text) in [
      (const ListingState.waiting(), '等目录回答', '一般几秒钟就有，这里会自己更新。'),
      (const ListingState.taken(), '目录收下了', '有的社群要先由目录的运营者审核，审核以后才搜得到。'),
      (const ListingState.noAnswer(), '连不上目录', '服务器会自己再试，不用重新上架。'),
      (
        const ListingState.unreachable(),
        '目录取不到社群的资料',
        '服务器会自己再试，不用重新上架。一直这样的话，请告诉服务器的运营者。',
      ),
      (_removed, '目录不收这个社群', '目录的运营者把它去掉了，在目录里搜不到它。要问原因，请找服务器的运营者。'),
      (
        const ListingState.refused(reason: ListingRefusal.serverRefused),
        '目录不收这个社群',
        '目录不收这台服务器上的社群，在目录里搜不到它。要问原因，请找服务器的运营者。',
      ),
      (
        const ListingState.refused(reason: ListingRefusal.inviteOnly),
        '目录不收这个社群',
        '目录只收可以自己加入或者申请加入的社群。',
      ),
      (
        const ListingState.refused(reason: ListingRefusal.other),
        '目录不收这个社群',
        '改资料解决不了。要问原因，请找服务器的运营者。',
      ),
      // The server is about to notice that the community is listed.
      (const ListingState.notListed(), '等目录回答', '一般几秒钟就有，这里会自己更新。'),
    ]) {
      testWidgets('is there for $state', (tester) async {
        await _open(tester, _answered(state));
        expect(_answer(tester), (title: title, text: text));
        // It is there with the page, and nothing that happens on it.
        final notice = tester.widget<NoticeCard>(key('listing.answer'));
        expect(notice.announce, isFalse);
        // What stands there says it already.
        expect(find.textContaining('目录过一会儿才更新'), findsNothing);
        // Nobody finds a community that the directory does not take.
        expect(
          find.textContaining('任何人都能在“社群”页搜到它'),
          state is ListingState_Refused ? findsNothing : findsOneWidget,
        );
      });

      testWidgets('may still find what was taken out, for $state', (
        tester,
      ) async {
        await _open(tester, _answered(state, listing: _never));
        expect(_answer(tester), switch (state) {
          ListingState_Waiting() ||
          ListingState_NoAnswer() ||
          ListingState_Unreachable() => (
            title: '目录里可能还有它',
            text: '目录还不知道已经下架，知道以前别人还可能搜到。服务器会自己接着告诉它。',
          ),
          _ => null,
        });
        expect(find.textContaining('目录过一会儿才更新'), findsOneWidget);
        expect(find.textContaining('任何人都能在“社群”页搜到它'), findsOneWidget);
      });
    }

    testWidgets('says why its operator took the community out of it', (
      tester,
    ) async {
      await _open(
        tester,
        _takenOff(reason: ReportReason.impersonation, message: _words),
      );
      expect(_answer(tester)?.text, contains('从 2026年6月29日 14:30 起'));
      final rule = find.byWidgetPredicate(
        (widget) =>
            widget is SectionRow &&
            (widget.title, widget.subtitle) == ('理由', '冒充别人'),
      );
      expect(rule, findsOneWidget);
      // Their words are by themselves, below a title that says whose they are.
      final said = find.descendant(
        of: key('why.words'),
        matching: find.byType(NoticeCard),
      );
      final card = tester.widget<NoticeCard>(said);
      expect((card.title, card.text), ('运营者写给你的话', _words));
      expect(card.actions, isEmpty);
      // Before them the app says in its own what no operator needs.
      final needs = find.byType(OperatorNeeds);
      expect(
        tester.getBottomLeft(needs).dy,
        lessThan(tester.getTopLeft(said).dy),
      );

      final asksThem = find.text('运营者没有写明，可以去问。');
      await _open(tester, _takenOff(message: _words));
      expect(find.text('理由'), findsNothing);
      expect(asksThem, findsNothing);
      expect(said, findsOneWidget);
      await _open(tester, _takenOff());
      expect(asksThem, findsOneWidget);
      expect(said, findsNothing);

      // Nobody claims that they gave none before the server knows.
      await _open(tester, _answered(_removed, directory: 'a.example'));
      expect(find.text('理由'), findsNothing);
      // The owner has taken it out as well.
      await _open(tester, _takenOff(message: _words, listing: _never));
      expect(_answer(tester), isNull);
      expect(key('listing.why'), findsNothing);
    });

    testWidgets('leads to whoever took the community out of it', (
      tester,
    ) async {
      final appeal = key('listing.appeal');
      const ours = 'directory.$_official';
      const text = '目录的运营者把它去掉了，在目录里搜不到它。';
      for (final (directory, server, whom, isOurs) in [
        (ours, _official, '', true),
        // Other servers use the official directory, too.
        (ours, elsewhere, '', true),
        (
          'directory.example.org',
          elsewhere,
          '觉得不对，或者已经改好了，可以请 directory.example.org 的运营者再看一次。'
              '不知道怎样找到他们，就问服务器的运营者。',
          false,
        ),
        // A server that is too old to say which directory it is.
        (null, _official, '要问原因，请找服务器的运营者。', true),
        (null, elsewhere, '要问原因，请找服务器的运营者。', false),
      ]) {
        await _open(
          tester,
          _answered(_removed, server: server, directory: directory),
        );
        final reason = '$directory for $server';
        expect(_answer(tester)?.text, '$text$whom', reason: reason);
        expect(appeal, isOurs ? findsOneWidget : findsNothing, reason: reason);
      }
      await _open(tester, _takenOff(directory: ours));
      await tapOn(tester, appeal);
      expect(systemOf(tester).opened, [
        'https://${UsirConstants.websiteDomain}/appeals',
      ]);
      // There is nobody to ask about these.
      for (final state in const [
        ListingState.refused(reason: ListingRefusal.inviteOnly),
        ListingState.taken(),
      ]) {
        await _open(tester, _answered(state, server: _official));
        expect(appeal, findsNothing, reason: '$state');
      }
    });

    testWidgets('says how to reach the operator where that helps', (
      tester,
    ) async {
      const ours = 'directory.$_official';
      const theirs = 'directory.example.org';
      for (final (state, directory, helps) in const [
        (_removed, theirs, true),
        (_removed, null, true),
        // Whoever runs the official directory has a page about it.
        (_removed, ours, false),
        (
          ListingState.refused(reason: ListingRefusal.serverRefused),
          ours,
          true,
        ),
        (ListingState.refused(reason: ListingRefusal.other), theirs, true),
        (ListingState.refused(reason: ListingRefusal.inviteOnly), null, false),
        (ListingState.unreachable(), theirs, true),
        (ListingState.noAnswer(), theirs, false),
        (ListingState.taken(), theirs, false),
      ]) {
        final reason = '$state of $directory';
        await _open(
          tester,
          _answered(state, server: here, directory: directory),
        );
        expect(
          find.text('怎样找到 $here 的运营者'),
          helps ? findsOneWidget : findsNothing,
          reason: reason,
        );
        await _open(
          tester,
          _answered(state, server: _official, directory: directory),
        );
        expect(
          find.byType(OperatorContactSection),
          findsNothing,
          reason: '$reason for the official server',
        );
      }

      // What no operator needs stands there once, wherever that is.
      for (final words in [null, _words]) {
        final communities = _takenOff(server: here, message: words);
        final core = _core(communities);
        core.phone.servers[here]!.update(contact: hereContact);
        await pumpPage(tester, core, _page(communities));
        expect(find.text('help@usir.test'), findsOneWidget);
        expect(
          find.textContaining('运营者用不着你的 12 个词'),
          findsOneWidget,
          reason: '$words',
        );
      }
    });

    testWidgets('says since when something is wrong', (tester) async {
      const since = Duration(hours: 2);
      final communities = _answered(
        const ListingState.noAnswer(),
        since: since,
      );
      await _open(tester, communities);
      expect(
        _answer(tester)?.text,
        '服务器会自己再试，不用重新上架。\n从 2026年7月1日 12:30 起就是这样。',
      );
      // Another way to show the time is no reason to ask. The app notices it
      // when something else about texts changes, too.
      tester.platformDispatcher
        ..alwaysUse24HourFormatTestValue = true
        ..textScaleFactorTestValue = 1.1;
      addTearDown(tester.platformDispatcher.clearAllTestValues);
      await settle(tester);
      expect(communities.inside.listingAsked, 1);
    });

    testWidgets('comes by itself, asked for less and less often', (
      tester,
    ) async {
      final communities = _answered(const ListingState.waiting());
      final community = communities.inside;
      await _open(tester, communities);
      expect(community.listingAsked, 1);
      for (final seconds in [3, 6, 12, 24, 48, 60, 60]) {
        final asked = community.listingAsked;
        await tester.pump(Duration(seconds: seconds - 1));
        expect(community.listingAsked, asked, reason: 'before $seconds s');
        await tester.pump(const Duration(seconds: 1));
        expect(community.listingAsked, asked + 1, reason: 'after $seconds s');
      }
      community.directoryAnswer = const ListingStatus(
        state: ListingState.taken(),
      );
      await tester.pump(const Duration(minutes: 1));
      await settle(tester);
      expect(_answer(tester)?.title, '目录收下了');
      // There is nothing more to come.
      final asked = community.listingAsked;
      await tester.pump(const Duration(minutes: 5));
      expect(community.listingAsked, asked);
    });

    testWidgets('is asked for once only, whatever else changes', (
      tester,
    ) async {
      final communities = _answered(
        const ListingState.taken(),
        since: const Duration(hours: 2),
      );
      final community = communities.inside;
      await _open(tester, communities);
      // Another view of the community has a list of tags of its own.
      community.current = MockCommunity.copyView(
        community.current,
        applications: 3,
        settings: MockCommunity.copySettings(
          community.current.settings!,
          listing: () => DirectoryListing(
            listed: true,
            category: _listed.category,
            tags: [..._listed.tags],
            lang: _listed.lang,
          ),
        ),
      );
      await settle(tester);
      expect(_answer(tester)?.title, '目录收下了');
      await tester.pump(const Duration(minutes: 5));
      expect(community.listingAsked, 1);
    });

    testWidgets('is asked for again when it is old', (tester) async {
      final communities = _answered(const ListingState.taken());
      final community = communities.inside;
      ListingStatus from(ListingState state, Duration ago) =>
          ListingStatus(state: state, answeredAtMs: before(ago));
      const old = Duration(hours: 5);
      Future<void> asks(List<int> pauses) async {
        for (final seconds in pauses) {
          final asked = community.listingAsked;
          await tester.pump(Duration(seconds: seconds - 1));
          expect(community.listingAsked, asked, reason: 'before $seconds s');
          await tester.pump(const Duration(seconds: 1));
          expect(community.listingAsked, asked + 1, reason: '$seconds s');
        }
      }

      // The server asks the directory again meanwhile, which may be out of
      // reach.
      community.directoryAnswer = from(const ListingState.taken(), old);
      await _open(tester, communities);
      await asks([3, 6, 12]);
      await tester.pump(const Duration(minutes: 5));
      expect(community.listingAsked, 4);
      expect(_answer(tester)?.title, '目录收下了');

      community
        ..listingAsked = 0
        ..directoryAnswer = from(const ListingState.taken(), old);
      await _open(tester, communities);
      await asks([3]);
      community.directoryAnswer = from(_removed, Duration.zero);
      await asks([6]);
      await settle(tester);
      expect(_answer(tester)?.title, '目录不收这个社群');
      // Screen readers say so: the user has read something else.
      final notice = tester.widget<NoticeCard>(key('listing.answer'));
      expect(notice.announce, isTrue);
      await tester.pump(const Duration(minutes: 5));
      expect(community.listingAsked, 3);
    });

    testWidgets('is asked for again until the server notices the listing', (
      tester,
    ) async {
      final communities = _answered(const ListingState.notListed());
      final community = communities.inside;
      await _open(tester, communities);
      community.directoryAnswer = null;
      await tester.pump(ListingAnswer.firstPause);
      await settle(tester);
      expect(community.listingAsked, 2);
      expect(_answer(tester)?.title, '目录收下了');
    });

    testWidgets('does not come for what nobody has listed', (tester) async {
      final communities = _owned(_never);
      await _open(tester, communities);
      await tester.pump(const Duration(minutes: 5));
      expect(_answer(tester), isNull);
      expect(communities.inside.listingAsked, 1);
    });

    testWidgets('is not the one from before a change', (tester) async {
      final communities = _answered(const ListingState.taken());
      final community = communities.inside;
      final late = community.listingWaits = Completer();
      await _open(tester, communities);
      community
        ..listingWaits = null
        ..directoryAnswer = const ListingStatus(state: ListingState.noAnswer());
      await _add(tester, '露营');
      await tapOn(tester, _list);
      late.complete();
      await settle(tester);
      expect(_answer(tester)?.title, '等目录回答');
      await tester.pump(ListingAnswer.firstPause);
      await settle(tester);
      expect(_answer(tester)?.title, '连不上目录');
    });

    testWidgets('is asked for as at first after a change', (tester) async {
      final communities = _answered(const ListingState.waiting());
      final community = communities.inside;
      await _open(tester, communities);
      for (final seconds in [3, 6, 12]) {
        await tester.pump(Duration(seconds: seconds));
      }
      // The next time would have been in 24 seconds.
      await tester.pump(const Duration(seconds: 20));
      expect(community.listingAsked, 4);
      await _add(tester, '露营');
      await tapOn(tester, _list);
      for (final seconds in [3, 6, 12]) {
        await tester.pump(Duration(seconds: seconds));
      }
      expect(community.listingAsked, 7);
    });

    testWidgets('is awaited anew after a change', (tester) async {
      final communities = _answered(const ListingState.taken());
      final community = communities.inside;
      await _open(tester, communities);
      expect(_answer(tester)?.title, '目录收下了');
      await _add(tester, '露营');
      await tapOn(tester, _list);
      // Not what it said about the tags from before, which the server may
      // still say for a moment.
      expect(_answer(tester)?.title, '等目录回答');
      expect(community.listingAsked, 1);
      community.directoryAnswer = const ListingStatus(
        state: ListingState.refused(reason: ListingRefusal.other),
      );
      await tester.pump(ListingAnswer.firstPause);
      await settle(tester);
      expect(community.listingAsked, 2);
      expect(_answer(tester)?.title, '目录不收这个社群');
    });

    for (final kind in [
      ErrorKind.network,
      ErrorKind.unavailable,
      ErrorKind.rateLimited,
    ]) {
      testWidgets('waits for what passes: ${kind.name}', (tester) async {
        final communities = _owned(_listed);
        final community = communities.inside
          ..listingStatusError = UsirError(
            kind: kind,
            code: 'ANY',
            message: 'mock',
          );
        await _open(tester, communities);
        expect(_answer(tester), (
          title: null,
          text: '还没有问到目录收了没有。连上网以后，这里会自己出现。',
        ));
        community.listingStatusError = null;
        await tester.pump(ListingAnswer.firstPause);
        await settle(tester);
        expect(_answer(tester)?.title, '目录收下了');
      });
    }

    testWidgets('stays when the phone gets offline', (tester) async {
      final communities = _answered(const ListingState.noAnswer());
      final community = communities.inside;
      await _open(tester, communities);
      community.listingStatusError = MockErrors.offline;
      await tester.pump(ListingAnswer.firstPause);
      await settle(tester);
      expect(community.listingAsked, 2);
      expect(_answer(tester)?.title, '连不上目录');
    });

    testWidgets('is nothing the phone needs for one that is not listed', (
      tester,
    ) async {
      final communities = _owned(_never);
      communities.inside.listingStatusError = MockErrors.offline;
      await _open(tester, communities);
      expect(_answer(tester), isNull);
    });

    for (final listing in [_never, _listed]) {
      testWidgets(
        'never comes on a server without one, listed: ${listing.listed}',
        (tester) async {
          final communities = _owned(listing);
          final community = communities.inside
            ..listingStatusError = MockDirectoryApi.unavailable;
          await _open(tester, communities);
          expect(_answer(tester), (
            title: '这台服务器没有连接社群目录',
            text: '上架了别人也搜不到。想用目录，请告诉服务器的运营者。',
          ));
          expect(find.textContaining('任何人都能在“社群”页搜到它'), findsNothing);
          await tester.pump(const Duration(minutes: 5));
          expect(community.listingAsked, 1);
        },
      );
    }

    testWidgets('is not asked for again when the server gives none', (
      tester,
    ) async {
      final communities = _owned(_listed);
      final community = communities.inside
        ..listingStatusError = MockErrors.noSession;
      await _open(tester, communities);
      expect(_answer(tester), isNull);
      await tester.pump(const Duration(minutes: 5));
      expect(community.listingAsked, 1);
    });
  });

  testWidgets('goes to what the directory says once it is listed', (
    tester,
  ) async {
    final communities = _owned(_never);
    // So small that the end of the page is far from its beginning.
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(320, 250);
    addTearDown(tester.view.reset);
    await pumpPage(tester, _core(communities), _page(communities));
    await tapOn(tester, key('listing.category.outdoors'));
    await typeInto(tester, _field, '爬山');
    await tapOn(tester, _list);
    final notice = key('listing.answer').hitTestable();
    expect(notice, findsOneWidget);
    expect(_answer(tester)?.title, '等目录回答');
    expect(tester.testTextInput.isVisible, isFalse);
    // Screen readers say what comes, for which nobody has to look.
    expect(tester.widget<NoticeCard>(notice).announce, isTrue);
    await tester.pump(ListingAnswer.firstPause);
    await settle(tester);
    expect(_answer(tester)?.title, '目录收下了');
    // The tag that was still in the field is one of the community now.
    tester.view.physicalSize = const Size(320, 2000);
    await settle(tester);
    expect(_tags(tester), ['#爬山']);
    expect(tester.widget<TextField>(_field).controller!.text, isEmpty);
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
