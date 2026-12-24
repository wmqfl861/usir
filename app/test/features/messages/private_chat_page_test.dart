// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/conversation/conversation_view.dart';
import 'package:usir_app/features/conversation/input_bar.dart';
import 'package:usir_app/features/messages/chat_info_page.dart';
import 'package:usir_app/features/messages/chat_texts.dart';
import 'package:usir_app/features/messages/choose_peer_page.dart';
import 'package:usir_app/features/messages/compose_request_page.dart';
import 'package:usir_app/features/messages/contact_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/request_page.dart';

import '../../support/page_goldens.dart';
import '../conversation/conversations.dart' show loadImages;
import 'pages.dart';

const _page = PrivateChatPage(chatId: 'chat');

/// A core with only [chat], which has two messages.
MockUsirApp _core(
  ChatSummary chat, {
  SessionPhase phase = SessionPhase.signedIn,
  List<RoomAccount> others = const [],
  ContactIdentity? identity,
  SendState sending = const SendState.delivered(),
}) {
  final readOnly = phase == SessionPhase.readOnly;
  final chats = MockChatsApi(chats: [chat]);
  chats.conversations['chat'] = MockConversation(
    'chat',
    items: [
      _message('1', 'Shall we go on Saturday?'),
      _message('2', 'Yes, at seven.', sending: sending),
    ],
    state: ConversationState(
      noSend: readOnly ? const NoSendReason.accountReadOnly() : null,
      unread: 0,
      unreadMentions: 0,
      mute: MuteState(muted: chat.muted),
      mayMentionEveryone: false,
      otherAccounts: others,
    ),
  );
  return signedIn(
    chats,
    phase: phase,
    security: MockSecurityApi(
      contacts: {const ContactRef.chat(chatId: 'chat'): ?identity},
    ),
  );
}

/// A message of the peer, or with [sending] one of the user.
TimelineItem _message(String id, String text, {SendState? sending}) =>
    TimelineItem.message(
      message: MessageView(
        messageId: id,
        outgoing: sending != null,
        sentAtMs: pictureTime
            .subtract(const Duration(minutes: 5))
            .millisecondsSinceEpoch,
        content: MessageContent.text(text: text, mentions: const []),
        mentionsMe: false,
        sending: sending,
        path: sending is SendState_Waiting ? null : MessagePath.direct,
        actions: const [MessageAction.quote],
      ),
    );

/// The peer keeps messages off the server, and their phone is not there.
const _waits = SendState.waiting(reason: WaitReason.peerChoice);

/// The field for writing, and the line in its place.
final _input = find.byType(InputBar);
final _closed = key('conversation.closed');

/// An account that somebody added to the room of the chat.
const _stranger = RoomAccount(userId: '@ueve:other.test', name: 'Ada');

/// The request of the user that [ada] has not answered.
final _requested = chatWith(
  state: ChatState.requested,
  request: requestOf(note: 'Hi Ada, Ben gave me your link.'),
);

void main() {
  setUpGoldens();

  pageGolden(
    'chat',
    page: () => PrivateChatPage(chatId: demoChats().first.chatId),
    core: demoCore,
    act: loadImages,
  );

  for (final (name, chat) in [
    ('chat_requested', _requested),
    ('chat_declined', chatWith(state: ChatState.declined)),
    ('chat_peer_left', chatWith(state: ChatState.peerLeft)),
    (
      'chat_server_blocked',
      chatWith(state: ChatState.peerLeft, ended: ChatEnd.serverBlocked),
    ),
    ('chat_blocked', chatWith(blocked: true)),
    // One alert that stops the chat, each.
    for (final alert in ChatAlert.values)
      if (alert.stopsSending) ('chat_${alert.name}', chatWith(alerts: [alert])),
  ]) {
    pageGolden(name, page: () => _page, core: () => _core(chat));
  }

  // The two that stop nothing.
  pageGolden(
    'chat_warnings',
    page: () => _page,
    core: () => _core(
      chatWith(alerts: [ChatAlert.extraAccount, ChatAlert.identityUpdating]),
      others: [_stranger],
    ),
  );

  pageGolden(
    'chat_read_only',
    page: () => _page,
    core: () => _core(chatWith(), phase: SessionPhase.readOnly),
  );

  // A message that goes once the peer opens the app.
  for (final (name, after) in [
    ('chat_nudge', (WidgetTester tester) async {}),
    (
      'chat_nudged',
      (tester) async {
        await tapOn(tester, agree);
        // Once the toast is gone from the lower edge.
        await tester.pump(const Duration(seconds: 5));
        await settle(tester);
      },
    ),
  ]) {
    pageGolden(
      name,
      page: () => _page,
      core: () => _core(chatWith(), sending: _waits),
      act: (tester) async {
        await tapOn(tester, key('message.nudge'));
        await after(tester);
      },
    );
  }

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

  testWidgets('there are messages once the peer accepts', (tester) async {
    final core = _core(_requested);
    await pumpPage(tester, core, _page);
    expect(find.text('请求已发出。对方接受以后，你们才能互相发消息。'), findsOneWidget);
    expect(find.byType(ConversationView), findsNothing);
    core.chatsApi.answerRequest('chat', accepted: true);
    await settle(tester);
    expect(_closed, findsNothing);
    expect(find.text('Yes, at seven.'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'See you.');
    await settle(tester);
    await tapOn(tester, key('input.send'));
    final sent = core.chatsApi.conversations['chat']!.items.last;
    expect(
      (sent as TimelineItem_Message).message.content,
      const MessageContent.text(text: 'See you.', mentions: []),
    );
    expect(find.text('See you.'), findsOneWidget);
  });

  testWidgets('when the peer leaves, writing ends', (tester) async {
    final core = _core(chatWith());
    await pumpPage(tester, core, _page);
    expect(_input, findsOneWidget);
    core.chatsApi.peerLeaves('chat');
    await settle(tester);
    expect(_input, findsNothing);
    expect(find.textContaining('对方退出了这段私聊，你发的'), findsOneWidget);
    expect(find.text('Yes, at seven.'), findsOneWidget);
  });

  testWidgets('a reminder asks the peer to open the app', (tester) async {
    final core = _core(chatWith(), sending: _waits);
    await pumpPage(tester, core, _page);
    Future<void> ask() async {
      await tapOn(tester, key('message.nudge'));
      await tapOn(tester, agree);
    }

    await ask();
    expect(core.chatsApi.nudges.single.$1, ada);
    expect(find.text('提醒发出去了'), findsOneWidget);

    core.chatsApi.nudgesPerHour = 1;
    await ask();
    expect(core.chatsApi.nudges, hasLength(1));
    expect(
      find.text('暂时不能再叫对方了，请 60 分钟后再试。对方一打开 App，消息就自动发出。'),
      findsOneWidget,
    );
  });

  testWidgets('an error of the chat is told in its words', (tester) async {
    final core = _core(chatWith());
    core.chatsApi.conversations['chat']!.refusal =
        MockChatErrors.identityRefused;
    await pumpPage(tester, core, _page);
    await tester.enterText(find.byType(TextField), 'See you.');
    await settle(tester);
    await tapOn(tester, key('input.send'));
    expect(find.textContaining('没有核对出对方的身份'), findsOneWidget);
    expect(find.text('See you.'), findsOneWidget);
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

  testWidgets('what the own server ended does not begin again from here', (
    tester,
  ) async {
    for (final (state, text) in [
      (ChatState.declined, '这个请求作废了'),
      (ChatState.peerLeft, '这段私聊结束了'),
    ]) {
      final chat = chatWith(state: state, ended: ChatEnd.serverBlocked);
      await pumpPage(tester, _core(chat), _page);
      expect(find.textContaining(text), findsOneWidget, reason: state.name);
      expect(key('chat.askAgain'), findsNothing, reason: state.name);
      expect(_input, findsNothing, reason: state.name);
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
    expect(_closed, findsNothing);
    expect(_input, findsOneWidget);
    expect(find.text('已取消拉黑'), findsOneWidget);
  });

  testWidgets('what the user did is told when the list knows it before', (
    tester,
  ) async {
    final chats = LateChats(chats: [chatWith(blocked: true)]);
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('chat.unblock'));
    expect(key('chat.unblock'), findsNothing);
    expect(find.text('已取消拉黑'), findsNothing);
    chats.answer.complete();
    await settle(tester);
    expect(find.text('已取消拉黑'), findsOneWidget);
    expect(find.byType(PrivateChatPage), findsOneWidget);
  });

  testWidgets('closes when the chat is gone before the answer', (tester) async {
    for (final (chat, button, said) in [
      (
        chatWith(state: ChatState.requested, request: requestOf()),
        'chat.withdraw',
        '已撤回请求',
      ),
      (
        chatWith(state: ChatState.incoming, request: requestOf()),
        'request.decline',
        '已拒绝',
      ),
      (
        chatWith(state: ChatState.incoming, request: requestOf()),
        'request.block',
        '已拉黑',
      ),
    ]) {
      final chats = LateChats(chats: [chat]);
      await pumpPage(tester, signedIn(chats), _page);
      await tapOn(tester, key(button));
      if (agree.evaluate().isNotEmpty) await tapOn(tester, agree);
      expect(chats.chats, isEmpty, reason: button);
      // Until then the page stays as it was.
      expect(key(button), findsOneWidget, reason: button);
      expect(find.text(said), findsNothing, reason: button);

      chats.answer.complete();
      await settle(tester);
      expect(belowPage, findsOneWidget, reason: button);
      expect(find.byType(PrivateChatPage), findsNothing, reason: button);
      expect(find.text(said), findsOneWidget, reason: button);
    }
  });

  testWidgets('a request that the user accepts becomes the chat', (
    tester,
  ) async {
    final chats = LateChats(
      chats: [chatWith(state: ChatState.incoming, request: requestOf())],
    );
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('request.accept'));
    expect(find.byType(RequestPage), findsNothing);
    expect(_input, findsOneWidget);
    chats.answer.complete();
    await settle(tester);
    expect(_input, findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('a request that its sender takes back is said to be gone', (
    tester,
  ) async {
    final core = _core(
      chatWith(state: ChatState.incoming, request: requestOf()),
    );
    await pumpPage(tester, core, _page);
    await core.chatsApi.deleteChat(chatId: 'chat');
    await settle(tester);
    expect(find.text('这个请求已经不在了'), findsOneWidget);
  });

  testWidgets('a chat that cannot be deleted stays with the error', (
    tester,
  ) async {
    final chats = LateChats(
      chats: [chatWith(state: ChatState.requested, request: requestOf())],
    )..error = MockErrors.storageFull;
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('chat.withdraw'));
    await tapOn(tester, agree);
    chats.answer.complete();
    await settle(tester);
    expect(find.byType(PrivateChatPage), findsOneWidget);
    expect(find.textContaining('空间'), findsOneWidget);
    // The page follows the list again.
    chats.answerRequest('chat', accepted: true);
    await settle(tester);
    expect(_input, findsOneWidget);
  });

  testWidgets('an alert that stops the chat is in place of the field', (
    tester,
  ) async {
    for (final alert in ChatAlert.values.where((alert) => alert.stopsSending)) {
      final core = _core(chatWith(alerts: [alert]));
      await pumpPage(tester, core, _page);
      expect(key('alert.${alert.name}'), findsOneWidget);
      expect(_input, findsNothing, reason: alert.name);
      core.chatsApi.updateChat(chatWith());
      await settle(tester);
      expect(key('alert.${alert.name}'), findsNothing);
      expect(_input, findsOneWidget, reason: alert.name);
    }
  });

  testWidgets('leads from an alert to what the user can do', (tester) async {
    for (final (alert, page) in [
      (ChatAlert.identityChanged, ContactPage),
      (ChatAlert.identityRefused, ContactPage),
      (ChatAlert.peerUnconfirmed, ContactPage),
      (ChatAlert.peerChoiceNeeded, ChoosePeerPage),
    ]) {
      final chat = chatWith(alerts: [alert]);
      await pumpPage(tester, _core(chat), _page);
      await tapOn(tester, key('alert.${alert.name}.open'));
      expect(find.byType(page), findsOneWidget, reason: alert.name);
    }
  });

  testWidgets('the chat goes on once the user confirmed the peer', (
    tester,
  ) async {
    final chat = chatWith(alerts: [ChatAlert.identityChanged]);
    await pumpPage(tester, _core(chat, identity: identityOf(wasReset)), _page);
    expect(_input, findsNothing);
    await tapOn(tester, key('alert.identityChanged.open'));
    await tapOn(tester, key('contact.confirm'));
    await tapOn(tester, agree);
    expect(find.byType(ContactPage), findsNothing);
    expect(key('alert.identityChanged'), findsNothing);
    expect(_input, findsOneWidget);
  });

  testWidgets('the chat goes on once the user chose the peer', (tester) async {
    final chat = chatWith(
      name: null,
      user: null,
      alerts: [ChatAlert.peerChoiceNeeded],
    );
    await pumpPage(
      tester,
      _core(
        chat,
        others: [
          _stranger,
          const RoomAccount(userId: ada),
        ],
      ),
      _page,
    );
    await tapOn(tester, key('alert.peerChoiceNeeded.open'));
    await tapOn(tester, key('choose.$ada'));
    await tapOn(tester, agree);
    expect(find.byType(ChoosePeerPage), findsNothing);
    expect(_input, findsOneWidget);
  });

  testWidgets('names an account that was added, and lets the user write', (
    tester,
  ) async {
    const another = RoomAccount(userId: '@umallory:other.test');
    await pumpPage(
      tester,
      _core(
        chatWith(alerts: [ChatAlert.extraAccount]),
        others: [_stranger, another],
      ),
      _page,
    );
    for (final account in [_stranger, another]) {
      expect(
        find.text('服务器把别的账号加进了这段私聊：${account.userId}。它读不到你们的消息。'),
        findsOneWidget,
      );
    }
    expect(_input, findsOneWidget);
    await tapOn(tester, key('alert.extraAccount'));
    expect(find.textContaining('它发的内容也不会显示'), findsOneWidget);
  });

  testWidgets('a request says every alert', (tester) async {
    await pumpPage(
      tester,
      _core(chatWith(state: ChatState.requested, alerts: ChatAlert.values)),
      _page,
    );
    final list = find.descendant(
      of: find.byType(ListView),
      matching: find.byType(Scrollable),
    );
    for (final alert in ChatAlert.values) {
      final card = key('alert.${alert.name}');
      await tester.scrollUntilVisible(card, 100, scrollable: list);
      expect(card, findsOneWidget);
    }
    // Which account the peer is comes before who that is.
    await tapOn(tester, key('alert.identityRefused.open'));
    expect(find.byType(ChoosePeerPage), findsOneWidget);
  });

  testWidgets(
    'nothing to do about an alert while the account can only be read',
    (tester) async {
      await pumpPage(
        tester,
        _core(
          chatWith(
            state: ChatState.requested,
            alerts: [ChatAlert.identityChanged],
          ),
          phase: SessionPhase.readOnly,
        ),
        _page,
      );
      expect(key('alert.identityChanged'), findsOneWidget);
      expect(key('alert.identityChanged.open'), findsNothing);
    },
  );

  testWidgets('a suspended account can see to its request, and withdraw it', (
    tester,
  ) async {
    final core = _core(
      chatWith(state: ChatState.requested, alerts: [ChatAlert.identityChanged]),
    )..phone.suspend(MockPhone.suspension());
    await pumpPage(tester, core, _page);
    expect(key('alert.identityChanged.open'), findsOneWidget);
    await tapOn(tester, key('chat.withdraw'));
    await tapOn(tester, agree);
    expect(core.chatsApi.chats, isEmpty);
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

  testWidgets('every chat of the demo data opens at what the list shows', (
    tester,
  ) async {
    for (final chat in demoChats()) {
      if (chat.lastMessage == null) continue;
      final core = demoCore();
      await pumpPage(tester, core, PrivateChatPage(chatId: chat.chatId));
      final last = core.chatsApi.conversations[chat.chatId]!.items
          .whereType<TimelineItem_Message>()
          .last
          .message;
      final shown = mockQuoted(last)!;
      expect(shown.kind, chat.lastMessage!.kind, reason: chat.chatId);
      expect(last.path, chat.lastMessage!.path, reason: chat.chatId);
      expect(find.byType(ConversationView), findsOneWidget);
      expect(tester.takeException(), isNull, reason: chat.chatId);
    }
  });

  testWidgets('in the demo each peer gets messages in another way', (
    tester,
  ) async {
    final core = demoCore();
    for (final (person, sending, path) in [
      (DemoPerson.yuan, const SendState.delivered(), MessagePath.direct),
      (DemoPerson.ada, const SendState.delivered(), MessagePath.relayed),
      (DemoPerson.gu, const SendState.sent(), MessagePath.server),
      (
        DemoPerson.shuqing,
        const SendState.waiting(reason: WaitReason.peerChoice),
        null,
      ),
      (DemoPerson.jiaming, const SendState.asksForServer(), null),
    ]) {
      final chatId = 'demo-chat-${person.name}';
      await pumpPage(tester, core, PrivateChatPage(chatId: chatId));
      await tester.enterText(find.byType(TextField), 'See you.');
      await settle(tester);
      await tapOn(tester, key('input.send'));
      await tester.pump(const Duration(seconds: 1));
      final conversation = core.chatsApi.conversations[chatId]!;
      final sent = (conversation.items.last as TimelineItem_Message).message;
      expect(sent.sending, sending, reason: person.name);
      expect(sent.path, path, reason: person.name);
      final chat = core.chatsApi.chats.first;
      expect(chat.chatId, chatId);
      expect(chat.lastMessage!.text, 'See you.');
      expect(chat.lastMessage!.path, path);
    }

    // The last one asked: now it may go through the server.
    await tapOn(tester, key('message.allow'));
    await tester.pump(const Duration(seconds: 1));
    final latest = core.chatsApi.chats.first.lastMessage!;
    expect(latest.path, MessagePath.server);
  });
}
