// SPDX-License-Identifier: AGPL-3.0-only

// The mock of ChatsApi behaves as core/usir-ffi/src/api/chats.rs documents:
// the list starts with the whole list, requests are sent once, blocking is
// per account, deleting a chat, the USIR_CHAT_* codes, repeated calls that
// do nothing, and streams that end instead of failing.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

const _me = '@me:usir.test';
const _alice = '@alice:usir.test';
const _bob = '@bob:hs2.usir.test';
const _now = 1797465600000;

/// Fails with a [UsirError] of [code] and [kind].
Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

ChatSummary _active(String chatId, String peer, {List<ChatAlert>? alerts}) =>
    ChatSummary(
      chatId: chatId,
      peerUserId: peer,
      state: ChatState.active,
      lastMessage: const ChatPreview(
        kind: PreviewKind.text,
        text: '你好',
        outgoing: false,
        sentAtMs: _now - 60000,
        path: MessagePath.server,
      ),
      unreadCount: 2,
      muted: false,
      blocked: false,
      alerts: alerts ?? const [],
    );

NewChat _to(ChatTarget target, {String? note, bool confirmed = false}) =>
    NewChat(target: target, note: note, noteViaServerConfirmed: confirmed);

/// What a listener of a stream got so far.
class _Seen<T> {
  _Seen(Stream<T> stream) {
    _subscription = stream.listen(
      events.add,
      onError: errors.add,
      onDone: () => done = true,
    );
  }

  final events = <T>[];
  final errors = <Object>[];
  var done = false;
  late final StreamSubscription<T> _subscription;

  Future<void> cancel() => _subscription.cancel();
}

/// Applies [batch] to [list] as the app does: in order, each position in
/// the list as it is after the changes before it.
void _apply(List<ChatSummary> list, List<ChatListDiff> batch) {
  for (final diff in batch) {
    switch (diff) {
      case ChatListDiff_Reset(:final items):
        list
          ..clear()
          ..addAll(items);
      case ChatListDiff_Insert(:final index, :final item):
        list.insert(index, item);
      case ChatListDiff_Update(:final index, :final item):
        list[index] = item;
      case ChatListDiff_Remove(:final index):
        list.removeAt(index);
    }
  }
}

List<String> _ids(List<ChatSummary> list) => [for (final c in list) c.chatId];

void main() {
  setUpAll(installThrowingCore);

  test('the list starts with the whole list alone, then the changes', () async {
    final api = MockChatsApi(
      chats: [_active('a', _alice), _active('b', _bob)],
      clock: () => _now,
    );
    final seen = _Seen(api.chatList());
    await pumpEventQueue();
    expect(seen.events, hasLength(1));
    expect(seen.events.single, hasLength(1));
    final reset = seen.events.single.single as ChatListDiff_Reset;
    expect(_ids(reset.items), ['a', 'b']);

    final id = api.receiveRequest(from: '@carol:usir.test', note: '读书会见过')!;
    await pumpEventQueue();
    expect(seen.events, hasLength(2));
    final insert = seen.events.last.single as ChatListDiff_Insert;
    expect(insert.index, 0);
    expect(insert.item.chatId, id);
    expect(insert.item.state, ChatState.incoming);
    expect(insert.item.request?.note, '读书会见过');
    expect(insert.item.request?.sentAtMs, _now);
    await seen.cancel();

    // A later listener starts from the list as it is now.
    final first = (await api.chatList().first).single as ChatListDiff_Reset;
    expect(_ids(first.items), [id, 'a', 'b']);
  });

  test('starting a chat sends the request once', () async {
    final api = MockChatsApi(
      names: {_alice: 'Alice'},
      requestsLeft: 5,
      clock: () => _now,
    );
    final seen = _Seen(api.chatList());
    final id = await api.startChat(
      chat: _to(const ChatTarget.user(userId: _alice), note: '你好'),
    );
    await pumpEventQueue();
    final insert = seen.events.last.single as ChatListDiff_Insert;
    expect(insert.index, 0);
    expect(insert.item.chatId, id);
    expect(insert.item.state, ChatState.requested);
    expect(insert.item.peerUserId, _alice);
    expect(insert.item.peerName, 'Alice');
    expect(insert.item.request?.note, '你好');
    expect(insert.item.request?.sourceCommunityId, isNull);
    expect(insert.item.request?.sentAtMs, _now);
    expect(api.requestsLeft, 4);

    // The chat with this peer is waiting: its ID, and nothing is sent.
    final again = await api.startChat(
      chat: _to(const ChatTarget.user(userId: _alice), note: '在吗'),
    );
    await pumpEventQueue();
    expect(again, id);
    expect(seen.events, hasLength(2));
    expect(api.requestsLeft, 4);

    // Also once it is active.
    api.answerRequest(id, accepted: true);
    expect(
      await api.startChat(chat: _to(const ChatTarget.user(userId: _alice))),
      id,
    );
    expect(api.requestsLeft, 4);
    await seen.cancel();
  });

  test(
    'the note of a request is the first message once it is accepted',
    () async {
      final api = MockChatsApi(names: {_alice: 'Alice'}, clock: () => _now);
      final sent = await api.startChat(
        chat: _to(const ChatTarget.user(userId: _alice), note: '你好'),
      );
      final came = api.receiveRequest(from: _bob, note: '在吗')!;
      final silent = api.receiveRequest(from: '@carol:usir.test')!;
      // One of them is open while it waits.
      final open = await api.openConversation(chatId: sent) as MockConversation;
      expect(open.items, isEmpty);
      api.answerRequest(sent, accepted: true);
      await api.acceptRequest(chatId: came, hideIp: false);
      await api.acceptRequest(chatId: silent, hideIp: false);

      ChatSummary shown(String id) =>
          api.chats.singleWhere((chat) => chat.chatId == id);
      ChatPreview preview(String text, {required bool outgoing}) => ChatPreview(
        kind: PreviewKind.text,
        text: text,
        outgoing: outgoing,
        sentAtMs: _now,
        path: MessagePath.server,
      );
      expect(shown(sent).lastMessage, preview('你好', outgoing: true));
      expect(shown(came).lastMessage, preview('在吗', outgoing: false));
      expect(shown(silent).lastMessage, isNull);
      for (final id in [sent, came, silent]) {
        expect(shown(id).unreadCount, 0);
      }

      Future<List<TimelineItem>> items(String id) async =>
          (await api.openConversation(chatId: id) as MockConversation).items;
      expect(await items(silent), isEmpty);
      final own = (await items(sent)).single as TimelineItem_Message;
      expect(
        own.message.content,
        const MessageContent.text(text: '你好', mentions: []),
      );
      expect(own.message.sending, const SendState.delivered());
      final others = (await items(came)).single as TimelineItem_Message;
      expect(others.message.outgoing, isFalse);
      expect(others.message.actions, isNot(contains(MessageAction.recall)));

      // It can be taken back like every other message.
      expect(own.message.actions, contains(MessageAction.recall));
      await open.recall(messageId: own.message.messageId);
      expect(
        open.message(own.message.messageId)!.content,
        const MessageContent.recalled(by: RecalledBy.sender),
      );
    },
  );

  test('a peer from a member list shows its account once it accepts', () async {
    final api = MockChatsApi(
      members: {
        ('!reading', 'm1'): const MockMember(userId: _bob, name: 'Bob'),
      },
      names: {_bob: 'Robert'},
    );
    final id = await api.startChat(
      chat: _to(
        const ChatTarget.member(communityId: '!reading', memberId: 'm1'),
      ),
    );
    var chat = api.chats.single;
    expect(chat.peerUserId, isNull);
    expect(chat.peerName, 'Bob');
    expect(chat.request?.sourceCommunityId, '!reading');

    // The same account by its ID is the same peer.
    expect(
      await api.startChat(chat: _to(const ChatTarget.user(userId: _bob))),
      id,
    );

    api.answerRequest(id, accepted: true);
    chat = api.chats.single;
    expect(chat.state, ChatState.active);
    expect(chat.peerUserId, _bob);
    expect(chat.peerName, 'Robert');
    expect(chat.request, isNull);

    // Incoming the same way: no account until this one accepts.
    final incoming = api.receiveRequest(from: _alice, community: '!reading')!;
    expect(api.chats.first.peerUserId, isNull);
    await api.acceptRequest(chatId: incoming, hideIp: false);
    expect(api.chats.first.peerUserId, _alice);
  });

  test(
    'a peer from a member list that declines stays without its account',
    () async {
      final api = MockChatsApi(
        members: {
          ('!reading', 'm1'): const MockMember(userId: _bob, name: 'Bob'),
        },
      );
      final seen = _Seen(api.chatList());
      final id = await api.startChat(
        chat: _to(
          const ChatTarget.member(communityId: '!reading', memberId: 'm1'),
          note: '读书会见过',
        ),
      );
      api.answerRequest(id, accepted: false);
      await pumpEventQueue();
      final update = seen.events.last.single as ChatListDiff_Update;
      for (final chat in [update.item, api.chats.single]) {
        expect(chat.state, ChatState.declined);
        expect(chat.peerUserId, isNull);
        expect(chat.peerName, 'Bob');
        expect(chat.request?.sourceCommunityId, '!reading');
        expect(chat.request?.note, '读书会见过');
      }
      await seen.cancel();
    },
  );

  test(
    'a seeded request through a member list has its account behind it',
    () async {
      final api = MockChatsApi(
        chats: const [
          ChatSummary(
            chatId: 'r',
            peerName: 'Bob',
            state: ChatState.incoming,
            request: ChatRequest(sourceCommunityId: '!reading', sentAtMs: _now),
            unreadCount: 0,
            muted: false,
            blocked: false,
            alerts: [],
          ),
        ],
        peers: {'r': _bob},
      );
      expect(api.chats.single.peerUserId, isNull);
      // The same account by its ID finds the waiting request.
      expect(
        await api.startChat(chat: _to(const ChatTarget.user(userId: _bob))),
        'r',
      );
      await api.acceptRequest(chatId: 'r', hideIp: false);
      expect(api.chats.single.peerUserId, _bob);
    },
  );

  test(
    'starting a chat with a peer whose request waits gives that chat',
    () async {
      final api = MockChatsApi(requestsLeft: 5);
      final incoming = api.receiveRequest(from: _alice, note: '你好')!;
      final seen = _Seen(api.chatList());
      await pumpEventQueue();
      expect(
        await api.startChat(
          chat: _to(const ChatTarget.user(userId: _alice), note: '在吗'),
        ),
        incoming,
      );
      await pumpEventQueue();
      // Nothing was sent: no new chat, no change, no request counted.
      expect(seen.events, hasLength(1));
      expect(api.chats.single.state, ChatState.incoming);
      expect(api.chats.single.request?.note, '你好');
      expect(api.requestsLeft, 5);
      await seen.cancel();
    },
  );

  test('invalid requests fail and send nothing', () async {
    final api = MockChatsApi(requestsLeft: 5);
    final seen = _Seen(api.chatList());
    const alice = ChatTarget.user(userId: _alice);

    await expectLater(
      api.startChat(chat: _to(alice, note: '字' * 501)),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    await expectLater(
      api.startChat(chat: _to(const ChatTarget.user(userId: _me))),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    await expectLater(
      api.startChat(
        chat: _to(const ChatTarget.member(communityId: '!c', memberId: 'x')),
      ),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await pumpEventQueue();
    expect(seen.events, hasLength(1));
    expect(api.requestsLeft, 5);

    // 500 characters are allowed, counted as characters, not UTF-16 units.
    await api.startChat(chat: _to(alice, note: '😀' * 500));
    expect(api.chats.single.request?.note?.runes.length, 500);
    await seen.cancel();
  });

  test(
    'a note under "never through the server" needs the confirmation',
    () async {
      final api = MockChatsApi(neverServerByDefault: true);
      const alice = ChatTarget.user(userId: _alice);

      await expectLater(
        api.startChat(chat: _to(alice, note: '你好')),
        _throwsUsir('USIR_CHAT_NOTE_UNCONFIRMED', ErrorKind.invalidInput),
      );
      expect(api.chats, isEmpty);

      // Without a note nothing needs confirming.
      await api.startChat(chat: _to(const ChatTarget.user(userId: _bob)));
      // With the confirmation the note goes.
      await api.startChat(chat: _to(alice, note: '你好', confirmed: true));
      expect(api.chats.first.request?.note, '你好');
      expect(api.chats, hasLength(2));
    },
  );

  test("the server's limit of requests passes through", () async {
    final api = MockChatsApi(requestsLeft: 1);
    final id = await api.startChat(
      chat: _to(const ChatTarget.user(userId: _alice)),
    );
    // The app can say when the user may try again.
    await expectLater(
      api.startChat(chat: _to(const ChatTarget.user(userId: _bob))),
      throwsA(
        isA<UsirError>()
            .having((e) => e.code, 'code', 'USIR_DM_REQUEST_LIMIT_EXCEEDED')
            .having((e) => e.kind, 'kind', ErrorKind.rateLimited)
            .having((e) => e.retryAfterMs, 'retryAfterMs', isNotNull),
      ),
    );
    expect(api.requestsLeft, 0);
    // The waiting chat costs nothing.
    expect(
      await api.startChat(chat: _to(const ChatTarget.user(userId: _alice))),
      id,
    );
    expect(api.chats, hasLength(1));
  });

  test('accepting a request, and again', () async {
    final api = MockChatsApi();
    final seen = _Seen(api.chatList());
    final id = api.receiveRequest(from: _alice)!;
    await api.acceptRequest(chatId: id, hideIp: false);
    await pumpEventQueue();
    final update = seen.events.last.single as ChatListDiff_Update;
    expect(update.index, 0);
    expect(update.item.state, ChatState.active);
    expect(update.item.request, isNull);

    // Accepting an active chat again does nothing.
    final batches = seen.events.length;
    await api.acceptRequest(chatId: id, hideIp: false);
    await pumpEventQueue();
    expect(seen.events, hasLength(batches));

    final outgoing = await api.startChat(
      chat: _to(const ChatTarget.user(userId: _bob)),
    );
    await expectLater(
      api.acceptRequest(chatId: outgoing, hideIp: false),
      _throwsUsir('USIR_CHAT_WRONG_STATE', ErrorKind.conflict),
    );
    await expectLater(
      api.acceptRequest(chatId: 'nope', hideIp: false),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );

    // Nor a request the peer declined, or a chat the peer left.
    api.answerRequest(outgoing, accepted: false);
    api.peerLeaves(id);
    for (final chatId in [outgoing, id]) {
      await expectLater(
        api.acceptRequest(chatId: chatId, hideIp: false),
        _throwsUsir('USIR_CHAT_WRONG_STATE', ErrorKind.conflict),
      );
    }
    expect(api.chats.map((c) => c.state), [
      ChatState.declined,
      ChatState.peerLeft,
    ]);
    await seen.cancel();
  });

  test('the own server ends chats and requests', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    final requested = await api.startChat(
      chat: _to(const ChatTarget.user(userId: _bob)),
    );
    api
      ..serverBlocksPeer('a')
      ..serverBlocksPeer(requested);
    expect(
      [for (final chat in api.chats) (chat.state, chat.ended)],
      [
        (ChatState.declined, ChatEnd.serverBlocked),
        (ChatState.peerLeft, ChatEnd.serverBlocked),
      ],
    );
    expect(
      () => api.serverBlocksPeer('a'),
      _throwsUsir('USIR_CHAT_WRONG_STATE', ErrorKind.conflict),
    );
  });

  test('accepting with "hide IP" needs a relay', () async {
    final api = MockChatsApi(relayAvailable: false);
    final id = api.receiveRequest(from: _alice)!;
    await expectLater(
      api.acceptRequest(chatId: id, hideIp: true),
      _throwsUsir('USIR_CHAT_NO_RELAY', ErrorKind.forbidden),
    );
    // The request stays unanswered.
    expect(api.chats.single.state, ChatState.incoming);
    expect((await api.chatSettings(chatId: id).first).hideIp, isNull);

    api.relayAvailable = true;
    await api.acceptRequest(chatId: id, hideIp: true);
    expect(api.chats.single.state, ChatState.active);
    final settings = await api.chatSettings(chatId: id).first;
    expect(settings.hideIp, isTrue);
    expect(settings.hideIpOn, isTrue);
  });

  test('declining takes the request out of the list', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    final seen = _Seen(api.chatList());
    final second = api.receiveRequest(from: _bob)!;
    final first = api.receiveRequest(from: '@carol:usir.test')!;
    expect(_ids(api.chats), [first, second, 'a']);

    await api.declineRequest(chatId: second);
    await pumpEventQueue();
    expect(seen.events.last, [const ChatListDiff.remove(index: 1)]);
    expect(_ids(api.chats), [first, 'a']);
    await expectLater(
      api.declineRequest(chatId: second),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await expectLater(
      api.openConversation(chatId: second),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await expectLater(
      api.declineRequest(chatId: 'a'),
      _throwsUsir('USIR_CHAT_WRONG_STATE', ErrorKind.conflict),
    );

    // A request the peer declined stays in the list, as declined.
    final outgoing = await api.startChat(
      chat: _to(const ChatTarget.user(userId: '@dave:usir.test')),
    );
    api.answerRequest(outgoing, accepted: false);
    expect(api.chats.first.state, ChatState.declined);
    expect(api.chats.first.request, isNotNull);
    await expectLater(
      api.declineRequest(chatId: outgoing),
      _throwsUsir('USIR_CHAT_WRONG_STATE', ErrorKind.conflict),
    );
    // Asking again after a refusal starts a new chat.
    final anew = await api.startChat(
      chat: _to(const ChatTarget.user(userId: '@dave:usir.test')),
    );
    expect(anew, isNot(outgoing));
    await seen.cancel();
  });

  test('blocking is per account, and doing it again does nothing', () async {
    final api = MockChatsApi(
      chats: [
        _active('a', _alice, alerts: const [ChatAlert.peerUnconfirmed]),
        _active('b', _bob),
      ],
    );
    final seen = _Seen(api.chatList());
    final declined = await api.startChat(
      chat: _to(const ChatTarget.user(userId: '@carol:usir.test')),
    );
    api.answerRequest(declined, accepted: false);
    final anew = await api.startChat(
      chat: _to(const ChatTarget.user(userId: '@carol:usir.test')),
    );
    await pumpEventQueue();
    final before = seen.events.length;

    await api.blockPeer(chatId: anew);
    await pumpEventQueue();
    expect(seen.events, hasLength(before + 1));
    final batch = seen.events.last.cast<ChatListDiff_Update>();
    expect([for (final d in batch) d.item.chatId], [anew, declined]);
    expect(batch.every((d) => d.item.blocked), isTrue);

    await api.blockPeer(chatId: anew);
    await api.blockPeer(chatId: declined);
    await pumpEventQueue();
    expect(seen.events, hasLength(before + 1));

    // Nobody knows yet whom that would block.
    final restored = MockChatsApi(
      chats: [
        _active('b', _bob, alerts: [ChatAlert.peerChoiceNeeded]),
      ],
    );
    await expectLater(
      restored.blockPeer(chatId: 'b'),
      throwsA(MockChatErrors.identityUnconfirmed),
    );
    expect(restored.chats.single.blocked, isFalse);

    // The others stay as they were, alerts and all.
    await api.blockPeer(chatId: 'a');
    expect(api.chats[2].blocked, isTrue);
    expect(api.chats[2].alerts, [ChatAlert.peerUnconfirmed]);
    expect(api.chats[3].blocked, isFalse);

    await api.unblockPeer(chatId: declined);
    await pumpEventQueue();
    expect(api.chats.where((c) => c.blocked).map((c) => c.chatId), ['a']);
    final batches = seen.events.length;
    await api.unblockPeer(chatId: anew);
    await pumpEventQueue();
    expect(seen.events, hasLength(batches));
    await expectLater(
      api.blockPeer(chatId: 'nope'),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await seen.cancel();
  });

  test('a block holds after its chat left, and stops new chats', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)], requestsLeft: 5);
    final seen = _Seen(api.chatList());
    await api.blockPeer(chatId: 'a');
    expect(api.blockedUserIds, {_alice});

    // The chat that is there is still given; its peer's requests do not
    // show.
    expect(
      await api.startChat(chat: _to(const ChatTarget.user(userId: _alice))),
      'a',
    );
    await pumpEventQueue();
    final batches = seen.events.length;
    expect(api.receiveRequest(from: _alice), isNull);

    // Without the chat, a new one fails until the account is unblocked, and
    // sends nothing.
    await api.deleteChat(chatId: 'a');
    await expectLater(
      api.startChat(chat: _to(const ChatTarget.user(userId: _alice))),
      _throwsUsir('USIR_CHAT_PEER_BLOCKED', ErrorKind.conflict),
    );
    await pumpEventQueue();
    expect(seen.events, hasLength(batches + 1));
    expect(api.chats, isEmpty);
    expect(api.requestsLeft, 5);

    // Blocking the sender of an unwanted request, then declining it: the
    // block stays when the request leaves the list.
    final bob = api.receiveRequest(from: _bob)!;
    await api.blockPeer(chatId: bob);
    await expectLater(
      api.acceptRequest(chatId: bob, hideIp: true),
      _throwsUsir('USIR_CHAT_PEER_BLOCKED', ErrorKind.conflict),
    );
    expect(api.chats.single.state, ChatState.incoming);
    expect((await api.chatSettings(chatId: bob).first).hideIp, isNull);
    await api.declineRequest(chatId: bob);
    expect(api.chats, isEmpty);
    expect(api.blockedUserIds, {_alice, _bob});
    expect(api.receiveRequest(from: _bob, note: '再看看'), isNull);
    await seen.cancel();
  });

  test('the blocked accounts: the whole list, again on every change', () async {
    final api = MockChatsApi(
      names: {_alice: 'Alice'},
      members: {
        ('!reading', 'm1'): const MockMember(userId: _bob, name: 'Bob'),
      },
    );
    final seen = _Seen(api.blockedAccounts());
    await pumpEventQueue();
    expect(seen.events, [isEmpty]);

    // An account the app knows by its ID, and one it knows only from a
    // member list: the list does not show whose account that is.
    await api.blockAccount(target: const ChatTarget.user(userId: _alice));
    const member = ChatTarget.member(communityId: '!reading', memberId: 'm1');
    await api.blockAccount(target: member);
    await pumpEventQueue();
    expect(seen.events, hasLength(3));
    expect(
      [for (final b in seen.events.last) (b.name, b.userId)],
      [('Alice', _alice), ('Bob', null)],
    );
    expect(api.blockedUserIds, {_alice, _bob});
    await expectLater(
      api.startChat(chat: _to(member)),
      _throwsUsir('USIR_CHAT_PEER_BLOCKED', ErrorKind.conflict),
    );

    // Doing it again, in either way, changes nothing.
    await api.blockAccount(target: member);
    await api.blockAccount(target: const ChatTarget.user(userId: _bob));
    await pumpEventQueue();
    expect(seen.events, hasLength(3));
    await expectLater(
      api.blockAccount(target: const ChatTarget.user(userId: _me)),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    await expectLater(
      api.blockAccount(
        target: const ChatTarget.member(communityId: '!c', memberId: 'x'),
      ),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );

    // Unblocked by its entry; the requests of the account show again.
    final bob = seen.events.last.last.blockId;
    await api.unblockAccount(blockId: bob);
    await api.unblockAccount(blockId: bob);
    await pumpEventQueue();
    expect(seen.events, hasLength(4));
    expect([for (final b in seen.events.last) b.userId], [_alice]);
    final request = api.receiveRequest(from: _bob, community: '!reading')!;

    // Blocked from its chat: no account in the entry either, until this
    // account accepted the request.
    await api.blockPeer(chatId: request);
    await pumpEventQueue();
    expect(seen.events.last.last.userId, isNull);
    await api.unblockPeer(chatId: request);
    await pumpEventQueue();
    final changes = seen.events.length;
    await api.unblockPeer(chatId: request);
    await pumpEventQueue();
    expect(seen.events, hasLength(changes));
    await api.acceptRequest(chatId: request, hideIp: false);
    await api.blockPeer(chatId: request);
    await pumpEventQueue();
    expect(seen.events.last.last.userId, _bob);
    // Unblocking the entry unblocks its chats.
    expect(api.chats.single.blocked, isTrue);
    await api.unblockAccount(blockId: seen.events.last.last.blockId);
    expect(api.chats.single.blocked, isFalse);

    // A later listener starts from the list as it is now.
    expect((await api.blockedAccounts().first).single.userId, _alice);
    await seen.cancel();
  });

  test('a peer whose account or identity stops a chat', () async {
    final api = MockChatsApi(
      peerErrors: {
        _alice: MockChatErrors.identityUnconfirmed,
        _bob: MockChatErrors.identityRefused,
        '@carol:usir.test': MockChatErrors.identityUpdating,
        '@nobody:usir.test': MockChatErrors.peerUnavailable,
      },
      requestsLeft: 5,
    );
    for (final (user, code, kind) in [
      (_alice, 'USIR_CHAT_IDENTITY_UNCONFIRMED', ErrorKind.conflict),
      (_bob, 'USIR_CHAT_IDENTITY_REFUSED', ErrorKind.forbidden),
      (
        '@carol:usir.test',
        'USIR_CHAT_IDENTITY_UPDATING',
        ErrorKind.unavailable,
      ),
      ('@nobody:usir.test', 'USIR_CHAT_PEER_UNAVAILABLE', ErrorKind.notFound),
    ]) {
      await expectLater(
        api.startChat(chat: _to(ChatTarget.user(userId: user))),
        _throwsUsir(code, kind),
      );
    }
    expect(api.chats, isEmpty);
    expect(api.requestsLeft, 5);

    // A request from such an account shows, and is not accepted.
    final request = api.receiveRequest(from: _alice)!;
    await expectLater(
      api.acceptRequest(chatId: request, hideIp: true),
      _throwsUsir('USIR_CHAT_IDENTITY_UNCONFIRMED', ErrorKind.conflict),
    );
    expect(api.chats.single.state, ChatState.incoming);
    expect((await api.chatSettings(chatId: request).first).hideIp, isNull);

    // The user confirmed it.
    api.peerErrors.remove(_alice);
    await api.acceptRequest(chatId: request, hideIp: false);
    expect(api.chats.single.state, ChatState.active);
  });

  test('deleting a chat takes it out of the list in every state', () async {
    final api = MockChatsApi(chats: [_active('a', _alice), _active('b', _bob)]);
    final incoming = api.receiveRequest(from: '@carol:usir.test')!;
    final requested = await api.startChat(
      chat: _to(const ChatTarget.user(userId: '@dave:usir.test')),
    );
    final declined = await api.startChat(
      chat: _to(const ChatTarget.user(userId: '@eve:usir.test')),
    );
    api.answerRequest(declined, accepted: false);
    api.peerLeaves('b');
    final seen = _Seen(api.chatList());
    final settings = _Seen(api.chatSettings(chatId: 'a'));
    final conversation = await api.openConversation(chatId: 'a');
    await pumpEventQueue();
    expect(_ids(api.chats), [declined, requested, incoming, 'a', 'b']);

    for (final (chatId, index) in [
      ('a', 3),
      (requested, 1),
      ('b', 2),
      (declined, 0),
      (incoming, 0),
    ]) {
      await api.deleteChat(chatId: chatId);
      await pumpEventQueue();
      expect(seen.events.last, [ChatListDiff.remove(index: index)]);
      await expectLater(
        api.deleteChat(chatId: chatId),
        _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
      );
    }
    expect(api.chats, isEmpty);
    expect(settings.done, isTrue);
    expect(api.conversations, isEmpty);

    // A new chat with the peer is another chat.
    final anew = await api.startChat(
      chat: _to(const ChatTarget.user(userId: _alice)),
    );
    expect(anew, isNot('a'));
    expect(await api.openConversation(chatId: anew), isNot(same(conversation)));
    await seen.cancel();
  });

  test('a seeded blocked chat blocks its account', () async {
    final blocked = _active('a', _alice);
    final api = MockChatsApi(
      chats: [
        ChatSummary(
          chatId: blocked.chatId,
          peerUserId: blocked.peerUserId,
          state: blocked.state,
          lastMessage: blocked.lastMessage,
          unreadCount: blocked.unreadCount,
          muted: blocked.muted,
          blocked: true,
          alerts: blocked.alerts,
        ),
      ],
    );
    expect(api.blockedUserIds, {_alice});
    expect((await api.blockedAccounts().first).single.userId, _alice);
    expect(api.receiveRequest(from: _alice), isNull);
  });

  test(
    'delivery settings follow the defaults unless the chat has its own',
    () async {
      final api = MockChatsApi(
        chats: [_active('a', _alice), _active('b', _bob)],
      );
      final a = _Seen(api.chatSettings(chatId: 'a'));
      final b = _Seen(api.chatSettings(chatId: 'b'));
      await pumpEventQueue();
      expect(a.events, [
        const ChatSettings(
          neverServerOn: false,
          hideIpOn: false,
          relayAvailable: true,
        ),
      ]);

      await api.setNeverServer(chatId: 'a', value: true);
      await pumpEventQueue();
      expect(a.events.last.neverServer, isTrue);
      expect(a.events.last.neverServerOn, isTrue);
      expect(b.events, hasLength(1));

      // The default changes the chat that follows it, not the other.
      api.neverServerByDefault = true;
      await pumpEventQueue();
      expect(a.events, hasLength(2));
      expect(b.events, hasLength(2));
      expect(b.events.last.neverServer, isNull);
      expect(b.events.last.neverServerOn, isTrue);

      // Following the default again.
      await api.setNeverServer(chatId: 'a', value: false);
      await api.setNeverServer(chatId: 'a', value: null);
      await pumpEventQueue();
      expect(a.events.last.neverServer, isNull);
      expect(a.events.last.neverServerOn, isTrue);

      // Setting what is there already changes nothing.
      final count = a.events.length;
      await api.setNeverServer(chatId: 'a', value: null);
      await pumpEventQueue();
      expect(a.events, hasLength(count));

      // A later listener starts from the settings as they are now.
      expect((await api.chatSettings(chatId: 'a').first).neverServerOn, isTrue);
      await a.cancel();
      await b.cancel();
    },
  );

  test('"hide IP" can be turned on only with a relay', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    final seen = _Seen(api.chatSettings(chatId: 'a'));
    await api.setHideIp(chatId: 'a', value: true);
    api.relayAvailable = false;
    await pumpEventQueue();
    expect(seen.events.last.relayAvailable, isFalse);
    expect(seen.events.last.hideIp, isTrue);

    await api.setHideIp(chatId: 'a', value: false);
    await expectLater(
      api.setHideIp(chatId: 'a', value: true),
      _throwsUsir('USIR_CHAT_NO_RELAY', ErrorKind.forbidden),
    );
    await api.setHideIp(chatId: 'a', value: null);
    await pumpEventQueue();
    expect(seen.events.last.hideIp, isNull);
    expect(seen.events.last.hideIpOn, isFalse);
    await seen.cancel();
  });

  test(
    'the settings of a chat that is not in the list end without a value',
    () async {
      final api = MockChatsApi();
      final seen = _Seen(api.chatSettings(chatId: 'nope'));
      await pumpEventQueue();
      expect(seen.events, isEmpty);
      expect(seen.errors, isEmpty);
      expect(seen.done, isTrue);
      await expectLater(
        api.setNeverServer(chatId: 'nope', value: true),
        _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
      );
      await expectLater(
        api.setHideIp(chatId: 'nope', value: true),
        _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
      );
    },
  );

  test('the settings stream ends when the chat leaves the list', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    final id = api.receiveRequest(from: _bob)!;
    final declined = _Seen(api.chatSettings(chatId: id));
    final kept = _Seen(api.chatSettings(chatId: 'a'));
    await pumpEventQueue();
    expect(declined.events, hasLength(1));

    await api.declineRequest(chatId: id);
    await pumpEventQueue();
    expect(declined.done, isTrue);
    expect(declined.errors, isEmpty);
    expect(kept.done, isFalse);
    // A new listener gets nothing.
    expect(await api.chatSettings(chatId: id).toList(), isEmpty);

    // The other chat's stream goes on.
    await api.setNeverServer(chatId: 'a', value: true);
    await pumpEventQueue();
    expect(kept.events.last.neverServerOn, isTrue);
    await kept.cancel();
  });

  test('a nudge goes to the peer of a chat, three times an hour', () async {
    var now = _now;
    final api = MockChatsApi(
      chats: [_active('a', _alice), _active('b', _bob), _active('c', _alice)],
      clock: () => now,
    );
    await api.nudge(chatId: 'a');
    now += 10 * Duration.millisecondsPerMinute;
    // Both chats are with Alice.
    await api.nudge(chatId: 'c');
    await api.nudge(chatId: 'a');
    await expectLater(
      api.nudge(chatId: 'c'),
      throwsA(
        MockChatErrors.nudgeLimitExceeded(
          retryAfterMs: 50 * Duration.millisecondsPerMinute,
        ),
      ),
    );
    await api.nudge(chatId: 'b');
    expect(api.nudges.map((nudge) => nudge.$1), [_alice, _alice, _alice, _bob]);

    now += 50 * Duration.millisecondsPerMinute;
    await api.nudge(chatId: 'a');
    await expectLater(
      api.nudge(chatId: 'a'),
      _throwsUsir('USIR_DM_NUDGE_LIMIT_EXCEEDED', ErrorKind.rateLimited),
    );

    // A new account gets fewer from its server.
    now += Duration.millisecondsPerHour;
    api.nudgesPerHour = 1;
    await api.nudge(chatId: 'a');
    await expectLater(
      api.nudge(chatId: 'a'),
      throwsA(MockChatErrors.nudgeLimitExceeded()),
    );
  });

  test('only the peer of an active chat can be nudged', () async {
    final api = MockChatsApi(
      chats: [
        _active('blocked', _alice),
        _active('third', _bob, alerts: [ChatAlert.extraAccount]),
        for (final alert in ChatAlert.values)
          if (alert != ChatAlert.extraAccount)
            _active(alert.name, '@${alert.name}:usir.test', alerts: [alert]),
      ],
      clock: () => _now,
    );
    await api.blockPeer(chatId: 'blocked');
    final asked = api.receiveRequest(from: '@carol:usir.test')!;
    final codes = {
      'nowhere': 'USIR_CLIENT_NOT_FOUND',
      'blocked': 'USIR_CHAT_PEER_BLOCKED',
      asked: 'USIR_CHAT_WRONG_STATE',
      'identityChanged': 'USIR_CHAT_IDENTITY_UNCONFIRMED',
      'peerChoiceNeeded': 'USIR_CHAT_IDENTITY_UNCONFIRMED',
      'peerUnconfirmed': 'USIR_CHAT_IDENTITY_UNCONFIRMED',
      'identityUpdating': 'USIR_CHAT_IDENTITY_UPDATING',
      'identityRefused': 'USIR_CHAT_IDENTITY_REFUSED',
    };
    for (final MapEntry(key: chat, value: code) in codes.entries) {
      await expectLater(
        api.nudge(chatId: chat),
        throwsA(isA<UsirError>().having((e) => e.code, chat, code)),
      );
    }
    expect(api.nudges, isEmpty);
    await api.nudge(chatId: 'third');
    expect(api.nudges, [(_bob, _now)]);
  });

  test('the batches rebuild the list in order', () async {
    final api = MockChatsApi(
      chats: [_active('a', _alice), _active('b', _bob)],
      clock: () => _now,
    );
    final local = <ChatSummary>[];
    final subscription = api.chatList().listen((batch) => _apply(local, batch));
    final carol = api.receiveRequest(from: '@carol:usir.test')!;
    final dave = await api.startChat(
      chat: _to(const ChatTarget.user(userId: '@dave:usir.test')),
    );
    await api.acceptRequest(chatId: carol, hideIp: false);
    api.answerRequest(dave, accepted: true);
    api.peerLeaves(dave);
    await api.blockPeer(chatId: 'b');
    // A new message moves "b" from the end to the top in one batch.
    final b = api.chats.last;
    api.updateChat(
      ChatSummary(
        chatId: b.chatId,
        peerUserId: b.peerUserId,
        state: b.state,
        lastMessage: const ChatPreview(
          kind: PreviewKind.image,
          outgoing: true,
          sentAtMs: _now,
          path: MessagePath.direct,
        ),
        unreadCount: 0,
        muted: b.muted,
        blocked: b.blocked,
        alerts: const [ChatAlert.identityChanged],
      ),
    );
    final eve = api.receiveRequest(from: '@eve:usir.test')!;
    await api.declineRequest(chatId: eve);
    await pumpEventQueue();

    expect(_ids(local), _ids(api.chats));
    expect(_ids(local), ['b', dave, carol, 'a']);
    expect(local.first.alerts, [ChatAlert.identityChanged]);
    expect(local.first.lastMessage?.path, MessagePath.direct);
    expect(local.last.lastMessage?.path, MessagePath.server);
    expect(local.first.blocked, isTrue);
    expect(local[1].state, ChatState.peerLeft);
    expect(local[2].state, ChatState.active);
    await subscription.cancel();
  });

  test('the other side can only answer what waits for it', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    final incoming = api.receiveRequest(from: _bob)!;
    expect(
      () => api.answerRequest(incoming, accepted: true),
      throwsA(
        isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.conflict),
      ),
    );
    expect(
      () => api.peerLeaves(incoming),
      throwsA(
        isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.conflict),
      ),
    );
    api.peerLeaves('a');
    expect(api.chats.last.state, ChatState.peerLeft);
  });

  test('one conversation per chat', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    final conversation = await api.openConversation(chatId: 'a');
    expect(await api.openConversation(chatId: 'a'), same(conversation));
    expect(api.conversations['a'], same(conversation));
    await expectLater(
      api.openConversation(chatId: 'nope'),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
  });

  test('a conversation says what stops its chat', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    await api.openConversation(chatId: 'a');
    NoSendReason? reason() => api.conversations['a']!.current.noSend;
    void alert(List<ChatAlert> alerts) {
      final chat = api.chats.single;
      api.updateChat(
        ChatSummary(
          chatId: chat.chatId,
          peerUserId: chat.peerUserId,
          state: chat.state,
          lastMessage: chat.lastMessage,
          unreadCount: chat.unreadCount,
          muted: chat.muted,
          blocked: chat.blocked,
          alerts: alerts,
        ),
      );
    }

    expect(reason(), isNull);
    // These two stop nothing.
    alert([ChatAlert.extraAccount, ChatAlert.identityUpdating]);
    expect(reason(), isNull);
    alert([ChatAlert.extraAccount, ChatAlert.identityChanged]);
    expect(
      reason(),
      const NoSendReason.chatAlert(alert: ChatAlert.identityChanged),
    );
    await api.blockPeer(chatId: 'a');
    expect(reason(), const NoSendReason.peerBlocked());
    await api.unblockPeer(chatId: 'a');
    alert([]);
    expect(reason(), isNull);
    api.peerLeaves('a');
    expect(reason(), const NoSendReason.chatNotActive());
  });

  test('a conversation keeps what has nothing to do with its chat', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    const readOnly = ConversationState(
      noSend: NoSendReason.accountReadOnly(),
      unread: 0,
      unreadMentions: 0,
      mute: MuteState(muted: false),
      mayMentionEveryone: false,
      otherAccounts: [],
    );
    api.conversations['a'] = MockConversation('a', state: readOnly);
    await api.openConversation(chatId: 'a');
    api.peerLeaves('a');
    expect(api.conversations['a']!.current, readOnly);
  });

  test('a conversation that no test filled begins as its chat is', () async {
    final chat = _active('a', _alice);
    final api = MockChatsApi(
      chats: [
        ChatSummary(
          chatId: chat.chatId,
          peerUserId: chat.peerUserId,
          state: chat.state,
          unreadCount: 3,
          muted: true,
          blocked: false,
          alerts: const [],
        ),
      ],
    );
    final conversation = await api.openConversation(chatId: 'a');
    await pumpEventQueue();
    expect(api.conversations['a']!.current.unread, 3);
    expect(api.chats.single.unreadCount, 3);
    expect(api.chats.single.muted, isTrue);

    await conversation.setMuted(muted: false);
    await pumpEventQueue();
    expect(api.chats.single.muted, isFalse);
  });

  test('trusting the peer ends the alerts about its identity', () async {
    final api = MockChatsApi(
      chats: [
        _active(
          'a',
          _alice,
          alerts: [ChatAlert.extraAccount, ChatAlert.identityChanged],
        ),
        _active('b', _bob, alerts: [ChatAlert.identityRefused]),
      ],
    );
    await api.openConversation(chatId: 'a');
    api.trustPeer(_alice);
    expect(api.chats.map((chat) => chat.alerts), [
      [ChatAlert.extraAccount],
      [ChatAlert.identityRefused],
    ]);
    expect(api.conversations['a']!.current.noSend, isNull);
  });

  test('a peer who is not as scanned stops its chats', () async {
    final api = MockChatsApi(
      chats: [
        _active('a', _alice, alerts: [ChatAlert.extraAccount]),
        // Something about it stops this one already.
        _active('b', _bob, alerts: [ChatAlert.identityRefused]),
      ],
    );
    await api.openConversation(chatId: 'a');
    api
      ..doubtPeer(_alice)
      ..doubtPeer(_bob);
    expect(api.chats.map((chat) => chat.alerts), [
      [ChatAlert.extraAccount, ChatAlert.identityChanged],
      [ChatAlert.identityRefused],
    ]);
    expect(
      api.conversations['a']!.current.noSend,
      const NoSendReason.chatAlert(alert: ChatAlert.identityChanged),
    );
  });

  test('the chat goes on with the peer that the user chose', () async {
    final api = MockChatsApi(
      chats: [
        _active('a', _bob, alerts: [ChatAlert.peerChoiceNeeded]),
      ],
      names: {_alice: 'Alice'},
    );
    api.conversations['a'] = MockConversation(
      'a',
      state: const ConversationState(
        unread: 2,
        unreadMentions: 0,
        mute: MuteState(muted: false),
        mayMentionEveryone: false,
        otherAccounts: [
          RoomAccount(userId: _alice, name: 'Alice'),
          RoomAccount(userId: _bob),
        ],
      ),
    );
    final conversation = await api.openConversation(chatId: 'a');
    await conversation.choosePeer(userId: _alice);
    final chat = api.chats.single;
    expect((chat.peerUserId, chat.peerName), (_alice, 'Alice'));
    expect(chat.alerts, isEmpty);
    expect(api.conversations['a']!.current.noSend, isNull);
    // Blocking the peer blocks this account from now on.
    await api.blockPeer(chatId: 'a');
    expect(api.blockedUserIds, {_alice});
  });

  test('the list shows what was read and muted in a conversation', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    final conversation = await api.openConversation(chatId: 'a');
    api.conversations['a']!.receive(
      const MessageView(
        messageId: 'm',
        outgoing: false,
        sentAtMs: 1,
        content: MessageContent.text(text: 'hi', mentions: []),
        mentionsMe: false,
        actions: [],
      ),
    );
    await pumpEventQueue();
    // Two were there before.
    expect(api.chats.single.unreadCount, 3);
    await conversation.markRead(messageId: 'm');
    await conversation.setMuted(muted: true);
    await pumpEventQueue();
    expect(api.chats.single.unreadCount, 0);
    expect(api.chats.single.muted, isTrue);

    // One that is gone changes nothing any more.
    await api.deleteChat(chatId: 'a');
    await conversation.setMuted(muted: false);
    await pumpEventQueue();
    expect(api.chats, isEmpty);
  });
}
