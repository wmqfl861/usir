// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/features/messages/chat_info_page.dart';
import 'package:usir_app/features/messages/choose_peer_page.dart';
import 'package:usir_app/features/messages/contact_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/reports/operator_report_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _page = ChatInfoPage(chatId: 'chat');

/// A chat that came back from the server, before the user has chosen who the
/// peer is.
ChatSummary _unchosen() =>
    chatWith(name: null, user: null, alerts: [ChatAlert.peerChoiceNeeded]);

void main() {
  setUpGoldens();

  pageGolden(
    'chat_info',
    page: () => _page,
    core: () => signedIn(MockChatsApi(chats: [chatWith()])),
  );

  pageGolden(
    'chat_info_unchosen',
    page: () => _page,
    core: () => signedIn(MockChatsApi(chats: [_unchosen()])),
  );

  // "Hide IP" stays on although the server has no relay any more.
  pageGolden(
    'chat_info_no_relay',
    page: () => _page,
    core: () => signedIn(
      MockChatsApi(
        chats: [chatWith()],
        relayAvailable: false,
        hideIpByDefault: true,
      ),
    ),
  );

  pageGolden(
    'chat_info_choose',
    page: () => _page,
    core: () => signedIn(MockChatsApi(chats: [chatWith()])),
    act: (tester) => tapOn(tester, key('info.neverServer')),
  );

  // What stays on the phone is in the question (#575).
  pageGolden(
    'chat_info_delete',
    page: () => _page,
    core: () => signedIn(MockChatsApi(chats: [chatWith()])),
    act: (tester) => tapOn(tester, key('info.delete')),
  );

  pageGolden(
    'chat_info_read_only',
    page: () => _page,
    core: () => signedIn(
      MockChatsApi(chats: [chatWith()]),
      phase: SessionPhase.readOnly,
    ),
  );

  pageGolden('chat_info_gone', page: () => _page);

  pageGolden(
    'chat_info_loading',
    page: () => _page,
    core: () => signedIn(SilentChats()),
  );

  testWidgets('opens what the phone knows about the peer', (tester) async {
    await pumpPage(tester, signedIn(MockChatsApi(chats: [chatWith()])), _page);
    await tapOn(tester, key('info.identity'));
    expect(find.byType(ContactPage), findsOneWidget);

    // It has no peer yet.
    await pumpPage(tester, signedIn(MockChatsApi(chats: [_unchosen()])), _page);
    await tapOn(tester, key('info.identity'));
    expect(find.byType(ChoosePeerPage), findsOneWidget);
  });

  testWidgets('blocks and reports nobody before the user chose the peer', (
    tester,
  ) async {
    // All of the page at once.
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 1600);
    addTearDown(tester.view.reset);
    final chats = MockChatsApi(chats: [_unchosen()]);
    await pumpPage(tester, signedIn(chats), _page);
    expect(find.text('还没有选定对方'), findsOneWidget);
    expect(key('info.block'), findsNothing);
    expect(key('info.report'), findsNothing);
    expect(key('info.delete'), findsOneWidget);

    chats.updateChat(chatWith());
    await settle(tester);
    expect(key('info.block'), findsOneWidget);
    expect(key('info.report'), findsOneWidget);
  });

  testWidgets('each setting can be on, off or as the default', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()], hideIpByDefault: true);
    await pumpPage(tester, signedIn(chats), _page);
    expect(find.text('跟随默认：关'), findsOneWidget);
    expect(find.text('跟随默认：开'), findsOneWidget);

    await tapOn(tester, key('info.neverServer'));
    await tapOn(tester, find.text('开'));
    expect((await settingsOf(tester, chats)).neverServer, isTrue);
    expect(find.text('开'), findsOneWidget);

    await tapOn(tester, key('info.hideIp'));
    await tapOn(tester, find.text('关'));
    expect((await settingsOf(tester, chats)).hideIp, isFalse);

    await tapOn(tester, key('info.hideIp'));
    await tapOn(tester, find.text('跟随默认设置'));
    expect((await settingsOf(tester, chats)).hideIp, isNull);
    expect(find.text('跟随默认：开'), findsOneWidget);

    // Closing the choice without one changes nothing.
    await tapOn(tester, key('info.neverServer'));
    await tester.tapAt(const Offset(10, 10));
    await settle(tester);
    expect((await settingsOf(tester, chats)).neverServer, isTrue);
  });

  testWidgets('follows the default while it changes', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await pumpPage(tester, signedIn(chats), _page);
    expect(find.text('跟随默认：关'), findsNWidgets(2));
    chats.neverServerByDefault = true;
    await settle(tester);
    expect(find.text('跟随默认：开'), findsOneWidget);
  });

  testWidgets('mutes and unmutes', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('info.mute'));
    expect(chats.chats.single.muted, isTrue);
    expect(chats.conversations['chat']!.isDisposed, isTrue);
    await tapOn(tester, key('info.mute'));
    expect(chats.chats.single.muted, isFalse);
  });

  testWidgets('without a relay "hide IP" cannot be turned on', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()], relayAvailable: false);
    await pumpPage(tester, signedIn(chats), _page);
    expect(find.text('你的服务器没有中继，不能隐藏 IP。'), findsOneWidget);
    await tapOn(tester, key('info.hideIp'));
    expect(find.text('关'), findsOneWidget);
    expect(find.text('开'), findsNothing);
  });

  testWidgets('says why a setting was not changed', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('info.hideIp'));
    // The relay goes while the user chooses.
    chats.relayAvailable = false;
    await tapOn(tester, find.text('开'));
    expect(find.text('你的服务器没有中继，不能隐藏 IP。'), findsNWidgets(2));
    expect((await settingsOf(tester, chats)).hideIp, isNull);
  });

  testWidgets('blocks and unblocks', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('info.block'));
    expect(find.textContaining('对方不会知道'), findsOneWidget);
    // The chat stays, and with it the way to report them.
    expect(find.textContaining('先举报再拉黑'), findsNothing);
    await tapOn(tester, agree);
    expect(chats.blockedUserIds, {ada});
    expect(key('info.block'), findsNothing);

    await tapOn(tester, key('info.unblock'));
    expect(chats.blockedUserIds, isEmpty);
    expect(key('info.block'), findsOneWidget);
  });

  testWidgets('deleting says what goes and what stays', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await pumpPage(
      tester,
      signedIn(chats),
      const PrivateChatPage(chatId: 'chat'),
    );
    await tapOn(tester, key('chat.info'));
    await tapOn(tester, key('info.delete'));
    for (final part in [
      '聊天记录会从这台手机上删掉，找不回来。',
      '对方会看到你退出了。',
      '手机和以后的备份里仍留着对方的账号 ID 和身份密钥，不留消息。',
    ]) {
      expect(find.textContaining(part), findsOneWidget, reason: part);
    }
    await tapOn(tester, refuse);
    expect(chats.chats, hasLength(1));

    await tapOn(tester, key('info.delete'));
    await tapOn(tester, agree);
    expect(chats.chats, isEmpty);
    // The page of the chat closes with the details.
    expect(belowPage, findsOneWidget);
    expect(find.text('已删除'), findsOneWidget);
  });

  testWidgets('after the peer left, deleting tells them nothing', (
    tester,
  ) async {
    final chats = MockChatsApi(chats: [chatWith(state: ChatState.peerLeft)]);
    await pumpPage(tester, signedIn(chats), _page);
    expect(key('info.neverServer'), findsNothing);
    await tapOn(tester, key('info.delete'));
    expect(find.textContaining('聊天记录会从这台手机上删掉'), findsOneWidget);
    expect(find.textContaining('对方会看到你退出了'), findsNothing);
  });

  testWidgets('changes nothing while the account can only be read', (
    tester,
  ) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await pumpPage(
      tester,
      signedIn(chats, phase: SessionPhase.readOnly),
      _page,
    );
    // This one would ask the servers.
    await tapOn(tester, key('info.identity'));
    expect(find.byType(ContactPage), findsNothing);
    for (final row in ['neverServer', 'hideIp', 'block', 'delete']) {
      await tapOn(tester, key('info.$row'));
      expect(agree, findsNothing, reason: row);
      expect(find.text('跟随默认设置'), findsNothing, reason: row);
    }
  });

  testWidgets('a suspended account has all but the report', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    final core = signedIn(chats)..phone.suspend(MockPhone.suspension());
    await pumpPage(tester, core, _page);
    await tapOn(tester, key('info.report'));
    expect(find.byType(OperatorReportPage), findsNothing);

    await tapOn(tester, key('info.mute'));
    expect(chats.chats.single.muted, isTrue);
    for (final row in ['neverServer', 'hideIp']) {
      await tapOn(tester, key('info.$row'));
      await tapOn(tester, find.text('开').last);
    }
    final settings = await settingsOf(tester, chats);
    expect((settings.neverServer, settings.hideIp), (true, true));
    await tapOn(tester, key('info.block'));
    await tapOn(tester, agree);
    expect(chats.blockedUserIds, {ada});
    await tapOn(tester, key('info.unblock'));
    expect(chats.blockedUserIds, isEmpty);
    await tapOn(tester, key('info.delete'));
    await tapOn(tester, agree);
    expect(chats.chats, isEmpty);
  });
}
