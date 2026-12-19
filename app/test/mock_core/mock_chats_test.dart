// SPDX-License-Identifier: AGPL-3.0-only

// The mock of ChatsApi behaves as core/usir-ffi/src/api/chats.rs documents:
// the list starts with the whole list, requests are sent once, the
// USIR_CHAT_* codes, and repeated calls that do nothing.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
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
    _subscription = stream.listen(events.add, onError: errors.add);
  }

  final events = <T>[];
  final errors = <Object>[];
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

    final id = api.receiveRequest(from: '@carol:usir.test', note: '读书会见过');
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

  test('a peer from a member list shows its account once it accepts', () async {
    final api = MockChatsApi(
      members: {
        ('!reading', 'm1'): const MockMember(userId: _bob, name: 'Bob'),
      },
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
    expect(chat.request, isNull);

    // Incoming the same way: no account until this one accepts.
    final incoming = api.receiveRequest(from: _alice, community: '!reading');
    expect(api.chats.first.peerUserId, isNull);
    await api.acceptRequest(chatId: incoming, hideIp: false);
    expect(api.chats.first.peerUserId, _alice);
  });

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
    await expectLater(
      api.startChat(chat: _to(const ChatTarget.user(userId: _bob))),
      _throwsUsir('USIR_DM_REQUEST_LIMIT_EXCEEDED', ErrorKind.rateLimited),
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
    final id = api.receiveRequest(from: _alice);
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
    await seen.cancel();
  });

  test('accepting with "hide IP" needs a relay', () async {
    final api = MockChatsApi(relayAvailable: false);
    final id = api.receiveRequest(from: _alice);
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
    final second = api.receiveRequest(from: _bob);
    final first = api.receiveRequest(from: '@carol:usir.test');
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

  test('settings of a chat that does not exist fail', () async {
    final api = MockChatsApi();
    final seen = _Seen(api.chatSettings(chatId: 'nope'));
    await pumpEventQueue();
    expect(seen.events, isEmpty);
    expect(
      seen.errors.single,
      isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.notFound),
    );
    await expectLater(
      api.setNeverServer(chatId: 'nope', value: true),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
    await expectLater(
      api.setHideIp(chatId: 'nope', value: true),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
  });

  test('the batches rebuild the list in order', () async {
    final api = MockChatsApi(
      chats: [_active('a', _alice), _active('b', _bob)],
      clock: () => _now,
    );
    final local = <ChatSummary>[];
    final subscription = api.chatList().listen((batch) => _apply(local, batch));
    final carol = api.receiveRequest(from: '@carol:usir.test');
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
        ),
        unreadCount: 0,
        muted: b.muted,
        blocked: b.blocked,
        alerts: const [ChatAlert.identityChanged],
      ),
    );
    final eve = api.receiveRequest(from: '@eve:usir.test');
    await api.declineRequest(chatId: eve);
    await pumpEventQueue();

    expect(_ids(local), _ids(api.chats));
    expect(_ids(local), ['b', dave, carol, 'a']);
    expect(local.first.alerts, [ChatAlert.identityChanged]);
    expect(local.first.blocked, isTrue);
    expect(local[1].state, ChatState.peerLeft);
    expect(local[2].state, ChatState.active);
    await subscription.cancel();
  });

  test('the other side can only answer what waits for it', () async {
    final api = MockChatsApi(chats: [_active('a', _alice)]);
    final incoming = api.receiveRequest(from: _bob);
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
}
