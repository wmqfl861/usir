// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/messages/chat_info_page.dart';
import 'package:usir_app/features/messages/compose_request_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/request_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _page = PrivateChatPage(chatId: 'chat');

/// A core with only [chat].
MockUsirApp _core(ChatSummary chat, {SessionPhase? phase}) => signedIn(
  MockChatsApi(chats: [chat]),
  phase: phase ?? SessionPhase.signedIn,
);

/// The request of the user that [ada] has not answered.
final _requested = chatWith(
  state: ChatState.requested,
  request: requestOf(note: 'Hi Ada, Ben gave me your link.'),
);

void main() {
  setUpGoldens();

  for (final (name, chat) in [
    ('chat_requested', _requested),
    ('chat_declined', chatWith(state: ChatState.declined)),
    ('chat_peer_left', chatWith(state: ChatState.peerLeft)),
    ('chat_blocked', chatWith(blocked: true)),
  ]) {
    pageGolden(name, page: () => _page, core: () => _core(chat));
  }

  // All at once, which they never are, to have them in one picture.
  pageGolden(
    'chat_alerts',
    size: const Size(360, 1200),
    page: () => _page,
    core: () => _core(chatWith(alerts: ChatAlert.values)),
  );

  pageGolden(
    'chat_read_only',
    page: () => _page,
    core: () => _core(chatWith(), phase: SessionPhase.readOnly),
  );

  pageGolden('chat_gone', page: () => _page);

  pageGolden(
    'chat_loading',
    page: () => _page,
    core: () => signedIn(SilentChats()),
  );

  testWidgets('an unanswered request can be withdrawn', (tester) async {
    final core = _core(_requested);
    await pumpPage(tester, core, _page);
    expect(find.text('Hi Ada, Ben gave me your link.'), findsOneWidget);

    await tapOn(tester, key('chat.withdraw'));
    expect(find.textContaining('对方不会再看到这个请求'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(core.chatsApi.chats, hasLength(1));

    await tapOn(tester, key('chat.withdraw'));
    await tapOn(tester, agree);
    expect(core.chatsApi.chats, isEmpty);
    expect(belowPage, findsOneWidget);
    expect(find.text('已撤回请求'), findsOneWidget);
  });

  testWidgets('the panel goes once the peer accepts', (tester) async {
    final core = _core(_requested);
    await pumpPage(tester, core, _page);
    expect(key('chat.panel'), findsOneWidget);
    core.chatsApi.answerRequest('chat', accepted: true);
    await settle(tester);
    expect(key('chat.panel'), findsNothing);
  });

  testWidgets('after the end, a new request is one tap away', (tester) async {
    for (final state in [ChatState.declined, ChatState.peerLeft]) {
      final core = _core(chatWith(state: state));
      await pumpPage(tester, core, _page);
      await tapOn(tester, key('chat.askAgain'));
      final page = tester.widget<ComposeRequestPage>(
        find.byType(ComposeRequestPage),
      );
      expect(page.userId, ada, reason: state.name);
      expect(page.name, 'Ada', reason: state.name);

      await tapOn(tester, key('compose.send'));
      expect(core.chatsApi.chats.first.state, ChatState.requested);
      await goBack(tester);
      expect(belowPage, findsOneWidget, reason: state.name);
    }
  });

  testWidgets('without the account there is no new request from here', (
    tester,
  ) async {
    await pumpPage(
      tester,
      _core(
        chatWith(
          user: null,
          state: ChatState.declined,
          request: requestOf(community: 'community'),
        ),
      ),
      _page,
    );
    expect(find.text('对方没有接受请求。'), findsOneWidget);
    expect(key('chat.askAgain'), findsNothing);
  });

  testWidgets('a blocked peer can be unblocked', (tester) async {
    final core = _core(chatWith(blocked: true));
    await pumpPage(tester, core, _page);
    await tapOn(tester, key('chat.unblock'));
    expect(core.chatsApi.blockedUserIds, isEmpty);
    expect(key('chat.panel'), findsNothing);
    expect(find.text('已取消拉黑'), findsOneWidget);
  });

  testWidgets('says every alert, and stops once it is over', (tester) async {
    final core = _core(chatWith(alerts: ChatAlert.values));
    await pumpPage(tester, core, _page);
    for (final alert in ChatAlert.values) {
      final card = key('alert.${alert.name}');
      await tester.scrollUntilVisible(card, 100);
      expect(card, findsOneWidget);
    }
    core.chatsApi.updateChat(chatWith());
    await settle(tester);
    for (final alert in ChatAlert.values) {
      expect(key('alert.${alert.name}'), findsNothing);
    }
  });

  testWidgets('a request of somebody else shows with its answers', (
    tester,
  ) async {
    await pumpPage(
      tester,
      _core(chatWith(state: ChatState.incoming, request: requestOf())),
      _page,
    );
    expect(find.byType(RequestPage), findsOneWidget);
    await tapOn(tester, key('request.accept'));
    expect(find.byType(RequestPage), findsNothing);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('opens the details', (tester) async {
    await pumpPage(tester, _core(chatWith()), _page);
    await tapOn(tester, key('chat.info'));
    expect(find.byType(ChatInfoPage), findsOneWidget);
  });
}
