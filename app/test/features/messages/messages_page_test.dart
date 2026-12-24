// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/messages/messages_page.dart';
import 'package:usir_app/features/messages/notices_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/start_chat_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

void main() {
  setUpGoldens();

  pageGolden('messages_empty', opened: false, page: () => const MessagesPage());

  pageGolden(
    'messages_loading',
    opened: false,
    page: () => const MessagesPage(),
    core: () => signedIn(SilentChats()),
  );

  // Every state of a chat, and every way its latest message can travel.
  pageGolden(
    'messages',
    opened: false,
    size: const Size(360, 1440),
    page: () => const MessagesPage(),
    core: demoCore,
  );

  pageGolden(
    'messages_read_only',
    opened: false,
    page: () => const MessagesPage(),
    core: () => signedIn(
      MockChatsApi(
        chats: [
          chatWith(),
          chatWith(id: 'other', name: 'Ben', user: ben),
        ],
      ),
      phase: SessionPhase.readOnly,
    ),
  );

  testWidgets('opens a chat, the notices and a new chat', (tester) async {
    await pumpPage(tester, demoCore(), const MessagesPage());

    await tapOn(tester, key('chat.demo-chat-yuan'));
    expect(find.byType(PrivateChatPage), findsOneWidget);
    await goBack(tester);

    await tapOn(tester, key('messages.notices'));
    expect(find.byType(NoticesPage), findsOneWidget);
    await goBack(tester);

    await tapOn(tester, key('messages.start'));
    expect(find.byType(StartChatPage), findsOneWidget);
  });

  testWidgets('a chat with a new message moves to the top', (tester) async {
    final chats = MockChatsApi(
      chats: [
        chatWith(id: 'first', name: 'First', user: ben),
        chatWith(id: 'second', name: 'Second'),
      ],
    );
    await pumpPage(tester, signedIn(chats), const MessagesPage());
    double top(String id) => tester.getTopLeft(key('chat.$id')).dy;
    expect(top('first'), lessThan(top('second')));

    chats.updateChat(
      chatWith(
        id: 'second',
        name: 'Second',
        unread: 1,
        last: ChatPreview(
          kind: PreviewKind.text,
          text: 'a new message',
          outgoing: false,
          sentAtMs: pictureTime.millisecondsSinceEpoch,
          path: MessagePath.direct,
        ),
      ),
    );
    await settle(tester);
    expect(top('second'), lessThan(top('first')));
    expect(find.textContaining('直连 · a new message'), findsOneWidget);
  });

  testWidgets('shows a name on one line, and the account without one', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(
        MockChatsApi(
          chats: [
            chatWith(name: 'Ada\n当面核对过\u202e'),
            chatWith(id: 'blank', name: '\u200b', user: ben),
          ],
        ),
      ),
      const MessagesPage(),
    );
    expect(find.text('Ada 当面核对过'), findsOneWidget);
    expect(find.text(ben), findsOneWidget);
  });

  testWidgets('says of a chat that is over whose doing it was', (tester) async {
    const byServer = ChatEnd.serverBlocked;
    final rows = [
      (ChatState.peerLeft, null, '对方已退出'),
      (ChatState.peerLeft, byServer, '已结束'),
      (ChatState.declined, null, '对方没有接受请求'),
      (ChatState.declined, byServer, '你的服务器不再和对方的服务器来往'),
    ];
    await pumpPage(
      tester,
      signedIn(
        MockChatsApi(
          chats: [
            for (final (index, (state, ended, _)) in rows.indexed)
              chatWith(id: '$index', state: state, ended: ended),
          ],
        ),
      ),
      const MessagesPage(),
    );
    for (final (index, (_, _, text)) in rows.indexed) {
      final row = key('chat.$index');
      expect(
        find.descendant(of: row, matching: find.textContaining(text)),
        findsOneWidget,
        reason: text,
      );
    }
  });

  testWidgets('a request is a notice until it is accepted', (tester) async {
    final chats = MockChatsApi();
    await pumpPage(tester, signedIn(chats), const MessagesPage());
    expect(find.text('还没有私聊'), findsOneWidget);

    final chat = chats.receiveRequest(from: ada, name: 'Ada')!;
    await settle(tester);
    expect(key('messages.notices'), findsOneWidget);
    expect(find.text('私聊请求：Ada'), findsOneWidget);
    expect(key('chat.$chat'), findsNothing);

    await chats.acceptRequest(chatId: chat, hideIp: false);
    await settle(tester);
    expect(key('messages.notices'), findsNothing);
    expect(key('chat.$chat'), findsOneWidget);
  });

  testWidgets('a request of a blocked account does not show', (tester) async {
    final chats = MockChatsApi();
    final chat = chats.receiveRequest(from: ada, name: 'Ada')!;
    await chats.blockPeer(chatId: chat);
    await pumpPage(tester, signedIn(chats), const MessagesPage());
    expect(find.text('还没有私聊'), findsOneWidget);
  });

  testWidgets('each row says to screen readers what it shows', (tester) async {
    final semantics = tester.ensureSemantics();
    await pumpPage(tester, demoCore(), const MessagesPage());
    final row = tester.getSemantics(
      find.descendant(
        of: key('chat.demo-chat-yuan'),
        matching: find.byType(MergeSemantics),
      ),
    );
    expect(row, isSemantics(isButton: true, hasTapAction: true));
    for (final text in ['周予安', '直连 · 那就周六早上七点，南门集合。', '2 条未读']) {
      expect(row.label, contains(text));
    }
    semantics.dispose();
  });

  testWidgets('nothing starts while the account can only be read', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(MockChatsApi(), phase: SessionPhase.readOnly),
      const MessagesPage(),
    );
    expect(find.byType(StatusBanner), findsOneWidget);
    for (final button in ['messages.start', 'messages.startFirst']) {
      await tester.tap(key(button), warnIfMissed: false);
      await settle(tester);
      expect(find.byType(StartChatPage), findsNothing);
    }
  });
}
