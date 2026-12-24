// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/request_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

/// A request of [ada] that waits for the answer.
ChatSummary _request({String? note, String? name = 'Ada'}) => chatWith(
  name: name,
  state: ChatState.incoming,
  request: requestOf(note: note),
);

const _page = RequestPage(chatId: 'chat');

void main() {
  setUpGoldens();

  // Through the member list of a community, so without an account.
  pageGolden(
    'request',
    page: () => const RequestPage(chatId: 'demo-chat-hemiao'),
    core: demoCore,
  );

  pageGolden(
    'request_hidden_ip',
    page: () => _page,
    core: () => signedIn(MockChatsApi(chats: [_request(note: 'Hi')])),
    act: (tester) => tapOn(tester, key('request.hideIp')),
  );

  // Through a link, without a name or a note, on a server without a relay.
  pageGolden(
    'request_no_relay',
    page: () => _page,
    core: () => signedIn(
      MockChatsApi(chats: [_request(name: null)], relayAvailable: false),
    ),
  );

  pageGolden(
    'request_error',
    page: () => _page,
    core: () => signedIn(
      MockChatsApi(
        chats: [_request(note: 'Hi')],
        peerErrors: {ada: MockChatErrors.identityUpdating},
      ),
    ),
    act: (tester) => tapOn(tester, key('request.accept')),
  );

  pageGolden(
    'request_read_only',
    page: () => _page,
    core: () => signedIn(
      MockChatsApi(chats: [_request(note: 'Hi')]),
      phase: SessionPhase.readOnly,
    ),
  );

  pageGolden('request_gone', page: () => _page);

  pageGolden(
    'request_loading',
    page: () => _page,
    core: () => signedIn(SilentChats()),
  );

  testWidgets('accepting opens the chat', (tester) async {
    final chats = MockChatsApi(chats: [_request()]);
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('request.accept'));
    expect(chats.chats.single.state, ChatState.active);
    expect((await settingsOf(tester, chats)).hideIp, isNull);
    expect(find.byType(PrivateChatPage), findsOneWidget);

    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('accepting hides the IP address when asked to', (tester) async {
    final chats = MockChatsApi(chats: [_request()]);
    await pumpPage(tester, signedIn(chats), _page);
    expect(find.text('接受以后，对方可能看到你的 IP 地址'), findsOneWidget);
    await tapOn(tester, key('request.hideIp'));
    expect(find.text('对方看不到你的 IP 地址'), findsOneWidget);
    await tapOn(tester, key('request.accept'));
    expect((await settingsOf(tester, chats)).hideIp, isTrue);
  });

  testWidgets('the switch shows the default of all chats', (tester) async {
    final chats = MockChatsApi(chats: [_request()], hideIpByDefault: true);
    await pumpPage(tester, signedIn(chats), _page);
    expect(tester.widget<Switch>(find.byType(Switch)).value, isTrue);

    // Off for this chat is a choice of its own.
    await tapOn(tester, key('request.hideIp'));
    await tapOn(tester, key('request.accept'));
    expect((await settingsOf(tester, chats)).hideIpOn, isFalse);
  });

  testWidgets('without a relay the address cannot be hidden', (tester) async {
    final chats = MockChatsApi(
      chats: [_request()],
      hideIpByDefault: true,
      relayAvailable: false,
    );
    await pumpPage(tester, signedIn(chats), _page);
    expect(find.text('你的服务器没有中继，不能隐藏 IP。'), findsOneWidget);
    expect(tester.widget<Switch>(find.byType(Switch)).onChanged, isNull);
    await tapOn(tester, key('request.accept'));
    expect(chats.chats.single.state, ChatState.active);
  });

  testWidgets('declining tells nobody and closes the page', (tester) async {
    final chats = MockChatsApi(chats: [_request()]);
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('request.decline'));
    expect(chats.chats, isEmpty);
    expect(belowPage, findsOneWidget);
    expect(find.text('已拒绝'), findsOneWidget);
  });

  testWidgets('blocking asks first', (tester) async {
    final chats = MockChatsApi(chats: [_request()]);
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('request.block'));
    expect(find.text('拉黑Ada？'), findsOneWidget);
    // The request goes with it, and with that the way to report it.
    expect(find.textContaining('先举报再拉黑'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(chats.blockedUserIds, isEmpty);
    expect(find.byType(RequestPage), findsOneWidget);

    await tapOn(tester, key('request.block'));
    await tapOn(tester, agree);
    expect(chats.blockedUserIds, {ada});
    expect(belowPage, findsOneWidget);
    expect(find.text('已拉黑'), findsOneWidget);
  });

  testWidgets('a failure stays on the page until the next try', (tester) async {
    final chats = MockChatsApi(
      chats: [_request()],
      peerErrors: {ada: MockChatErrors.identityUpdating},
    );
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('request.accept'));
    final error = find.text('对方正在更换身份密钥，一般几秒钟就好。请 60 秒后再试。');
    expect(error, findsOneWidget);
    expect(chats.chats.single.state, ChatState.incoming);

    chats.peerErrors.clear();
    await tapOn(tester, key('request.accept'));
    expect(chats.chats.single.state, ChatState.active);
  });

  testWidgets('says that somebody else is in the chat', (tester) async {
    final chats = MockChatsApi(
      chats: [_request()],
      peerErrors: {
        ada: const UsirError(
          kind: ErrorKind.forbidden,
          code: 'USIR_DM_THIRD_ACCOUNT',
          message: 'a private chat has two accounts',
        ),
      },
    );
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('request.accept'));
    expect(find.textContaining('这段私聊里不只你们两个账号'), findsOneWidget);
  });

  testWidgets('says so when the request is withdrawn meanwhile', (
    tester,
  ) async {
    final chats = MockChatsApi(chats: [_request()]);
    await pumpPage(tester, signedIn(chats), _page);
    await chats.deleteChat(chatId: 'chat');
    await settle(tester);
    expect(find.text('这个请求已经不在了'), findsOneWidget);
    expect(key('request.accept'), findsNothing);
  });

  testWidgets('a note is plain text, however it looks', (tester) async {
    const note = 'https://usir.example/ <b>now</b>\n[click](https://x.example)';
    final chats = MockChatsApi(chats: [_request(note: note)]);
    await pumpPage(tester, signedIn(chats), _page);
    final text = tester.widget<Text>(find.text(note));
    expect(text.data, note);
    expect(text.textSpan, isNull);
  });

  testWidgets('a suspended account can refuse, but not accept', (tester) async {
    /// The page on a phone whose account is suspended.
    Future<MockChatsApi> open() async {
      final chats = MockChatsApi(chats: [_request()]);
      final core = signedIn(chats)..phone.suspend(MockPhone.suspension());
      await pumpPage(tester, core, _page);
      return chats;
    }

    final declined = await open();
    for (final button in ['accept', 'report']) {
      expect(canTap(tester, key('request.$button')), isFalse, reason: button);
    }
    await tapOn(tester, key('request.decline'));
    expect(declined.chats, isEmpty);
    expect(belowPage, findsOneWidget);

    final blocked = await open();
    await tapOn(tester, key('request.block'));
    await tapOn(tester, agree);
    expect(blocked.blockedUserIds, {ada});
    expect(belowPage, findsOneWidget);
  });
}
