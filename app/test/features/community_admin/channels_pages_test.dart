// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/features/community_admin/channel_page.dart';
import 'package:usir_app/features/community_admin/edit_channels_page.dart';

import 'people.dart';

const _page = EditChannelsPage(communityId: hiking);
const _addPage = AddChannelPage(communityId: hiking);

/// [hiking], which belongs to the user, with its four channels.
TestCommunities _owned() =>
    TestCommunities(views: [managed(role: CommunityRole.owner)]);

ChannelView _channel(TestCommunities communities, String key) => communities
    .inside
    .current
    .channels
    .firstWhere((channel) => channel.key == key);

ChannelPage _pageOf(TestCommunities communities, String key) =>
    ChannelPage(communityId: hiking, channel: _channel(communities, key));

/// The keys of the channels as the page shows them, from top to bottom.
List<String> _order(WidgetTester tester) {
  final rows = [
    for (final row in keyStarting('edit.').evaluate())
      (
        tester.getTopLeft(find.byElementPredicate((e) => e == row)).dy,
        (row.widget.key! as ValueKey<String>).value.substring(5),
      ),
  ]..sort((a, b) => a.$1.compareTo(b.$1));
  return [for (final (_, name) in rows) name];
}

/// Drags [channel] by its handle, [rows] rows down.
Future<void> _drag(WidgetTester tester, String channel, int rows) async {
  final row = key('edit.$channel');
  final handle = find.descendant(
    of: row,
    matching: find.byIcon(Icons.drag_handle),
  );
  final height = tester.getSize(row).height;
  final finger = await tester.startGesture(tester.getCenter(handle));
  await tester.pump(const Duration(milliseconds: 50));
  for (var i = 0; i < 10; i++) {
    await finger.moveBy(Offset(0, (rows + rows.sign * 0.1) * height / 10));
    await tester.pump(const Duration(milliseconds: 50));
  }
  await finger.up();
  await settle(tester);
}

void main() {
  setUpGoldens();

  pageGolden(
    'channels_edit',
    page: () => _page,
    core: () => signedIn(_owned()),
  );
  pageGolden(
    'channel_add',
    page: () => _addPage,
    core: () => signedIn(_owned()),
    act: (tester) => typeInto(tester, key('channel.name'), '路线讨论'),
  );
  pageGolden(
    'channel',
    page: () => _pageOf(_owned(), 'routes'),
    core: () => signedIn(_owned()),
  );
  pageGolden(
    'channel_stays',
    page: () => _pageOf(_owned(), 'news'),
    core: () => signedIn(_owned()),
  );
  pageGolden(
    'channel_delete',
    page: () => _pageOf(_owned(), 'routes'),
    core: () => signedIn(_owned()),
    act: (tester) => tapOn(tester, key('setting.delete')),
  );

  group('the order', () {
    testWidgets('changes with the handles', (tester) async {
      final communities = _owned();
      await pumpPage(tester, signedIn(communities), _page);
      expect(_order(tester), ['news', 'general', 'routes', 'files']);
      await _drag(tester, 'news', 2);
      expect(_order(tester), ['general', 'routes', 'news', 'files']);
      await _drag(tester, 'files', -3);
      expect(_order(tester), ['files', 'general', 'routes', 'news']);
      expect(communities.inside.changes, const [
        CommunityChange.moveChannel(key: 'news', position: 2),
        CommunityChange.moveChannel(key: 'files', position: 0),
      ]);
      expect(
        [
          for (final channel in communities.inside.current.channels)
            channel.key,
        ],
        ['files', 'general', 'routes', 'news'],
      );
    });

    testWidgets('changes for people who cannot see the page', (tester) async {
      final semantics = tester.ensureSemantics();
      final communities = _owned();
      await pumpPage(tester, signedIn(communities), _page);
      tester.semantics.customAction(
        find.semantics.byLabel(RegExp('综合聊天')),
        const CustomSemanticsAction(label: '下移'),
      );
      await settle(tester);
      expect(_order(tester), ['news', 'routes', 'general', 'files']);
      semantics.dispose();
    });

    testWidgets('goes back when a move does not go through, and says why', (
      tester,
    ) async {
      final communities = _owned();
      communities.inside.changeError = offline;
      await pumpPage(tester, signedIn(communities), _page);
      await _drag(tester, 'news', 1);
      expect(_order(tester), ['news', 'general', 'routes', 'files']);
      expect(find.textContaining('连不上服务器'), findsOneWidget);
      communities.inside.changeError = null;
      await _drag(tester, 'news', 1);
      expect(_order(tester), ['general', 'news', 'routes', 'files']);
      expect(find.textContaining('连不上服务器'), findsNothing);
    });

    testWidgets('is that of the community until the server confirms it', (
      tester,
    ) async {
      final communities = _owned();
      communities.inside.confirmsChanges = false;
      await pumpPage(tester, signedIn(communities), _page);
      await _drag(tester, 'news', 1);
      expect(_order(tester), ['news', 'general', 'routes', 'files']);
      expect(find.textContaining('它还没有确认'), findsOneWidget);
      communities.inside.applyUnconfirmed();
      await settle(tester);
      expect(_order(tester), ['general', 'news', 'routes', 'files']);
      expect(find.textContaining('它还没有确认'), findsNothing);
    });

    testWidgets('stays while the account is read only', (tester) async {
      await pumpPage(
        tester,
        signedIn(_owned(), phase: SessionPhase.readOnly),
        _page,
      );
      expect(find.byIcon(Icons.drag_handle), findsNothing);
      expect(canTap(tester, key('channels.add')), isFalse);
      await tapOn(tester, key('edit.routes'));
      expect(find.byType(ChannelPage), findsNothing);
    });
  });

  testWidgets('leads to one more channel and to each that is there', (
    tester,
  ) async {
    final communities = _owned();
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, key('channels.add'));
    await typeInto(tester, key('channel.name'), ' 装备 ');
    await tapOn(tester, key('setting.add'));
    expect(find.text('频道加好了'), findsOneWidget);
    expect(communities.inside.changes, const [
      CommunityChange.addChannel(name: '装备'),
    ]);
    expect(find.text('装备'), findsOneWidget);

    await tapOn(tester, key('edit.routes'));
    await typeInto(tester, key('channel.name'), '走哪条线');
    await tapOn(tester, key('setting.save'));
    expect(find.text('走哪条线'), findsOneWidget);
    expect(find.text('路线讨论'), findsNothing);

    await tapOn(tester, key('edit.routes'));
    await tapOn(tester, key('setting.delete'));
    expect(find.text('删除频道“走哪条线”？'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(find.byType(ChannelPage), findsOneWidget);
    await tapOn(tester, key('setting.delete'));
    await tapOn(tester, agree);
    expect(find.byType(ChannelPage), findsNothing);
    expect(find.text('走哪条线'), findsNothing);
    expect(_order(tester), hasLength(4));
  });

  testWidgets('offers no more channels than the server allows', (tester) async {
    final core = signedIn(
      _owned(),
      server: MockServer(
        name: 'usir.test',
        limits: const ServerLimits(
          ownedCommunities: 10,
          joinedCommunities: 200,
          members: 5000,
          channels: 4,
        ),
      ),
    );
    await pumpPage(tester, core, _page);
    expect(find.text('已经有 4 个频道，到了服务器的上限。'), findsOneWidget);
    expect(canTap(tester, key('channels.add')), isFalse);
  });

  testWidgets('says the limit when the server knows it better', (tester) async {
    final communities = _owned();
    communities.inside.changeError = MockCommunityErrors.overLimit(
      'channels',
      4,
    );
    await pumpPage(tester, signedIn(communities), _addPage);
    await typeInto(tester, key('channel.name'), '装备');
    await tapOn(tester, key('setting.add'));
    expect(find.text('已经有 4 个频道，到了服务器的上限。'), findsOneWidget);
  });

  testWidgets('takes no name that is there, empty or too long', (tester) async {
    final communities = _owned();
    await pumpPage(tester, signedIn(communities), _addPage);
    expect(canTap(tester, key('setting.add')), isFalse);
    await typeInto(tester, key('channel.name'), '路线讨论 ');
    expect(find.text('已经有叫这个名字的频道了'), findsOneWidget);
    expect(canTap(tester, key('setting.add')), isFalse);
    await typeInto(tester, key('channel.name'), '路' * 65);
    expect(find.text('最多 64 个字'), findsOneWidget);
    expect(canTap(tester, key('setting.add')), isFalse);
    await typeInto(tester, key('channel.name'), '路' * 64);
    expect(canTap(tester, key('setting.add')), isTrue);
  });

  testWidgets('keeps the two channels that every community has', (
    tester,
  ) async {
    for (final (name, says) in [('news', '群公告频道不能删除'), ('files', '群文件不能删除')]) {
      final communities = _owned();
      await pumpPage(tester, signedIn(communities), _pageOf(communities, name));
      expect(key('setting.delete'), findsNothing, reason: name);
      expect(find.textContaining(says), findsOneWidget, reason: name);
      await typeInto(tester, key('channel.name'), '新名字');
      await tapOn(tester, key('setting.save'));
      expect(_channel(communities, name).name, '新名字');
    }
  });

  testWidgets('says so when the channel is gone meanwhile', (tester) async {
    final communities = _owned();
    await pumpPage(
      tester,
      signedIn(communities),
      _pageOf(communities, 'routes'),
    );
    await communities.inside.change(
      change: const CommunityChange.removeChannel(key: 'routes'),
    );
    await settle(tester);
    expect(find.text('这个频道已经没有了'), findsOneWidget);
    expect(keyStarting('setting.'), findsNothing);
  });

  testWidgets('is nothing for somebody who is no longer the owner', (
    tester,
  ) async {
    final communities = _owned();
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside.demoted();
    await settle(tester);
    expect(_order(tester), isEmpty);
    expect(find.text('你现在不能管理这个社群'), findsOneWidget);
  });
}
