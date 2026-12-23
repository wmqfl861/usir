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
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/pinned_news.dart';
import 'package:usir_app/features/conversation/text_page.dart';

import '../conversation/conversations.dart' as talk;
import 'communities.dart';

void main() {
  setUpGoldens();

  const page = CommunityPage(communityId: hiking, channel: 'news');

  /// [hiking] with [news] in its announcements, the oldest first.
  TestCommunities withNews(
    List<MessageView> news, {
    CommunityRole role = CommunityRole.member,
    List<String> pinned = const [],
  }) {
    final communities = TestCommunities(
      views: [
        communityIn(
          const CommunityState.member(),
          role: role,
          channels: [
            channelIn('news', '群公告', kind: ChannelKind.announcement),
            channelIn('general', '综合聊天'),
          ],
        ),
      ],
      members: [
        memberIn('ada', 'Ada', role: CommunityRole.owner),
        memberIn('me', '小满', role: role),
      ],
    );
    communities.inside
      ..channels['news'] = MockConversation(
        'room-news',
        items: [for (final message in news) talk.item(message)],
        state: role == CommunityRole.member
            ? talk.closed(const NoSendReason.adminsOnly())
            : MockConversation.openState,
      )
      ..pinned = pinned;
    return communities;
  }

  /// Opens the announcements in [communities].
  Future<void> open(WidgetTester tester, TestCommunities communities) async {
    await pumpPage(tester, signedIn(communities), page);
    await settle(tester);
  }

  /// Chooses [entry] from the menu of the announcement with [text].
  Future<void> choose(WidgetTester tester, String text, String entry) async {
    await tester.longPress(find.text(text));
    await settle(tester);
    await tapOn(tester, find.text(entry));
  }

  Finder bar(String text) =>
      find.descendant(of: find.byType(PinnedBar), matching: find.text(text));

  pageGolden(
    'pinned',
    core: demoCore,
    page: () => PinnedPage(communityId: DemoCommunity.hiking.id),
    act: settle,
  );

  pageGolden(
    'pinned_none',
    core: () => signedIn(withNews(const [])),
    page: () => const PinnedPage(communityId: hiking),
    act: settle,
  );

  testWidgets('shows what was pinned last above the announcements', (
    tester,
  ) async {
    final communities = withNews([
      talk.incoming('first', '七点集合'),
      talk.incoming('second', '带雨衣\n和手电'),
    ]);
    await open(tester, communities);
    expect(find.byType(PinnedBar), findsNothing);
    communities.inside.pinned = ['first'];
    await settle(tester);
    expect(bar('置顶公告'), findsOneWidget);
    expect(bar('七点集合'), findsOneWidget);
    communities.inside.pinned = ['second', 'first'];
    await settle(tester);
    expect(bar('置顶公告（2 条）'), findsOneWidget);
    expect(bar('带雨衣 和手电'), findsOneWidget);
    // Whoever wrote it took it back.
    communities.inside.channels['news']!.recallByOther('second');
    await settle(tester);
    expect(bar('置顶公告'), findsOneWidget);
    expect(bar('七点集合'), findsOneWidget);
    communities.inside.pinned = [];
    await settle(tester);
    expect(find.byType(PinnedBar), findsNothing);
  });

  testWidgets('lets the owner and the admins pin and unpin', (tester) async {
    final communities = withNews([
      talk.incoming('first', '七点集合'),
      talk.incoming('second', '带雨衣'),
    ], role: CommunityRole.admin);
    await open(tester, communities);
    await choose(tester, '七点集合', '置顶');
    expect(communities.inside.pinned, ['first']);
    expect(bar('七点集合'), findsOneWidget);
    await choose(tester, '带雨衣', '置顶');
    expect(communities.inside.pinned, ['second', 'first']);
    // The bar shows the same text now.
    await tester.longPress(find.text('带雨衣').last);
    await settle(tester);
    expect(find.text('置顶'), findsNothing);
    await tapOn(tester, find.text('取消置顶'));
    expect(communities.inside.pinned, ['first']);
  });

  testWidgets('offers no pins to ordinary members, or in other channels', (
    tester,
  ) async {
    for (final role in [CommunityRole.member, CommunityRole.admin]) {
      final communities = withNews([
        talk.incoming('first', '七点集合'),
      ], role: role);
      communities.inside.channels['general'] = MockConversation(
        'room-general',
        items: [talk.item(talk.incoming('chat', '几点？'))],
      );
      await open(tester, communities);
      await tester.longPress(find.text('七点集合'));
      await settle(tester);
      final admin = role == CommunityRole.admin;
      expect(find.text('置顶'), admin ? findsOneWidget : findsNothing);
      await tester.tapAt(const Offset(10, 10));
      await settle(tester);
      await tapOn(tester, key('channel.general'));
      await settle(tester);
      await tester.longPress(find.text('几点？'));
      await settle(tester);
      expect(find.text('复制'), findsOneWidget);
      expect(find.text('置顶'), findsNothing);
    }
  });

  testWidgets('pins only what everyone can read', (tester) async {
    final communities = withNews([
      talk.outgoing('sending', '正在发出', sending: const SendState.sending()),
      talk.outgoing(
        'failed',
        '没有发出',
        sending: const SendState.failed(error: offline),
      ),
      talk.outgoing('sent', '已经发出去了'),
    ], role: CommunityRole.owner);
    await open(tester, communities);
    for (final (text, can) in [
      ('正在发出', false),
      ('没有发出', false),
      ('已经发出去了', true),
    ]) {
      await tester.longPress(find.text(text));
      await settle(tester);
      expect(find.text('置顶'), can ? findsOneWidget : findsNothing);
      await tester.tapAt(const Offset(10, 10));
      await settle(tester);
    }
  });

  testWidgets('says why pinning did not work', (tester) async {
    final communities = withNews([
      for (var number = 0; number <= MockCommunity.maxPinned; number++)
        talk.incoming('$number', '公告 $number'),
    ], role: CommunityRole.admin);
    communities.inside.pinned = [
      for (var number = 1; number <= MockCommunity.maxPinned; number++)
        '$number',
    ];
    tester.view.physicalSize = const Size(1200, 4000);
    addTearDown(tester.view.reset);
    await open(tester, communities);
    await choose(tester, '公告 0', '置顶');
    expect(find.text('最多置顶 10 条公告。先取消一条，再置顶这一条。'), findsOneWidget);
    communities.inside.changeError = offline;
    await choose(tester, '公告 10', '取消置顶');
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    expect(communities.inside.pinned, hasLength(10));
  });

  testWidgets('shows all pinned ones, and goes to one among the others', (
    tester,
  ) async {
    final communities = withNews(
      [
        talk.incoming('old', '老公告', ago: const Duration(days: 60)),
        for (var number = 1; number < 200; number++)
          talk.incoming(
            '$number',
            '公告 $number',
            ago: Duration(hours: 300 - number),
          ),
      ],
      pinned: ['199', 'old'],
    );
    await open(tester, communities);
    expect(find.text('老公告'), findsNothing);
    await tapOn(tester, key('pinned.open'));
    await settle(tester);
    expect(find.byType(PinnedPage), findsOneWidget);
    // An ordinary member changes nothing here.
    expect(find.text('取消置顶'), findsNothing);
    await tapOn(tester, key('pinned.show.old'));
    await settle(tester);
    expect(find.byType(PinnedPage), findsNothing);
    expect(find.text('老公告'), findsOneWidget);
  });

  testWidgets('unpins on the page of all pinned ones', (tester) async {
    final communities = withNews(
      [talk.incoming('first', '七点集合'), talk.incoming('second', '带雨衣')],
      role: CommunityRole.owner,
      pinned: ['second', 'first'],
    );
    await open(tester, communities);
    await tapOn(tester, key('pinned.open'));
    await settle(tester);
    communities.inside.changeError = offline;
    await tapOn(tester, key('pinned.unpin.first'));
    // Beside the one that it is about.
    expect(
      find.descendant(
        of: key('pinned.first'),
        matching: find.textContaining('连不上服务器'),
      ),
      findsOneWidget,
    );
    communities.inside.changeError = null;
    await tapOn(tester, key('pinned.unpin.first'));
    expect(find.textContaining('连不上服务器'), findsNothing);
    expect(key('pinned.first'), findsNothing);
    expect(key('pinned.second'), findsOneWidget);
    await tapOn(tester, key('pinned.unpin.second'));
    expect(find.text('没有置顶的公告'), findsOneWidget);
    await goBack(tester);
    expect(find.byType(PinnedBar), findsNothing);
  });

  testWidgets('changes nothing for an account that can only be read', (
    tester,
  ) async {
    final communities = withNews(
      [talk.incoming('first', '七点集合')],
      role: CommunityRole.owner,
      pinned: ['first'],
    );
    await pumpPage(
      tester,
      signedIn(communities, phase: SessionPhase.readOnly),
      page,
    );
    await settle(tester);
    await tester.longPress(find.text('七点集合').last);
    await settle(tester);
    expect(find.text('复制'), findsOneWidget);
    expect(find.text('取消置顶'), findsNothing);
    await tester.tapAt(const Offset(10, 10));
    await settle(tester);
    await tapOn(tester, key('pinned.open'));
    await settle(tester);
    expect(key('pinned.show.first'), findsOneWidget);
    expect(key('pinned.unpin.first'), findsNothing);
  });

  testWidgets('shortens a very long one, and shows all of it', (tester) async {
    final long = List.filled(300, '集合的地点是南门。').join();
    await open(
      tester,
      withNews([talk.incoming('long', long)], pinned: ['long']),
    );
    await tapOn(tester, key('pinned.open'));
    await settle(tester);
    expect(find.text(long, findRichText: true), findsNothing);
    await tapOn(tester, key('message.wholeText'));
    expect(find.byType(MessageTextPage), findsOneWidget);
  });
}
