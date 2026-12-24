// SPDX-License-Identifier: AGPL-3.0-only

// The mock of Conversation behaves as core/usir-ffi/src/api/conversation.rs
// documents: windows that stay within their limit and always show a stretch
// of the conversation, loading that fails and is tried again, gaps, sending
// with its states, recalling, the answers a private chat asks for,
// attachments, drafts, notifications, and conversations that can only be
// read.

import 'dart:async';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/list_changes.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';

const _now = 1797465600000;

Matcher _throwsCode(String code) =>
    throwsA(isA<UsirError>().having((e) => e.code, 'code', code));

MessageView _message(
  String id, {
  int? at,
  bool outgoing = false,
  String? text,
  MessageContent? content,
  bool mentionsMe = false,
  SendState? sending,
  List<MessageAction>? actions,
  Quote? quote,
}) => MessageView(
  messageId: id,
  sender: MessageSender(
    memberId: outgoing ? 'me' : 'other',
    name: outgoing ? 'Me' : 'Ada',
  ),
  outgoing: outgoing,
  sentAtMs: at ?? _now,
  content:
      content ?? MessageContent.text(text: text ?? 'text $id', mentions: []),
  quote: quote,
  mentionsMe: mentionsMe,
  sending: sending ?? (outgoing ? const SendState.delivered() : null),
  actions:
      actions ??
      const [MessageAction.quote, MessageAction.forward, MessageAction.report],
);

/// [count] messages, `m0` first, one a second.
List<TimelineItem> _messages(int count) => [
  for (var i = 0; i < count; i++)
    TimelineItem.message(
      message: _message('m$i', at: _now - (count - i) * 1000),
    ),
];

ConversationState _state({
  NoSendReason? noSend,
  int unread = 0,
  int mentions = 0,
  MuteState mute = const MuteState(muted: false),
  List<RoomAccount> others = const [],
}) => ConversationState(
  noSend: noSend,
  unread: unread,
  unreadMentions: mentions,
  mute: mute,
  mayMentionEveryone: false,
  otherAccounts: others,
);

/// What a page has of a window: the list that the changes make, and the
/// ends.
class _Reader {
  _Reader(this.window) {
    _items = window.items().listen((batch) {
      batches.add(batch);
      for (final change in batch) {
        applyTimelineChange(items, change);
      }
    });
    _edges = window.edges().listen(edges.add);
  }

  static Future<_Reader> open(
    MockConversation conversation, [
    WindowStart start = const WindowStart.latest(),
  ]) async {
    final reader = _Reader(await conversation.openWindow(start: start));
    await pumpEventQueue();
    return reader;
  }

  final MessageWindow window;
  final List<TimelineItem> items = [];
  final List<List<TimelineDiff>> batches = [];
  final List<WindowEdges> edges = [];
  late final StreamSubscription<void> _items;
  late final StreamSubscription<void> _edges;

  List<String> get ids => [for (final item in items) mockItemId(item)];

  Future<void> close() async {
    await _items.cancel();
    await _edges.cancel();
    window.dispose();
  }
}

void main() {
  group('windows', () {
    test('open at the latest messages and reach back to the first', () async {
      final conversation = MockConversation('c', items: _messages(250));
      final reader = await _Reader.open(conversation);
      expect(reader.window.place(), const WindowPlace());
      expect(reader.batches.single.single, isA<TimelineDiff_Reset>());
      expect(reader.ids, [for (var i = 150; i < 250; i++) 'm$i']);
      expect(
        reader.edges.single,
        const WindowEdges(older: WindowEdge.more(), newer: WindowEdge.end()),
      );

      await reader.window.loadOlder();
      await reader.window.loadOlder();
      await pumpEventQueue();
      expect(reader.ids, [for (var i = 0; i < 250; i++) 'm$i']);
      expect(
        reader.edges.last.older,
        const WindowEdge.end(start: HistoryStart.beginning()),
      );
      final batches = reader.batches.length;
      await reader.window.loadOlder();
      await pumpEventQueue();
      expect(reader.batches, hasLength(batches));
      await reader.close();
      expect(conversation.windows, isEmpty);
    });

    test('never have more than 300 items', () async {
      final conversation = MockConversation('c', items: _messages(1000));
      final reader = await _Reader.open(conversation);
      for (var i = 0; i < 9; i++) {
        await reader.window.loadOlder();
        await pumpEventQueue();
        expect(reader.items.length, lessThanOrEqualTo(300));
      }
      expect(reader.ids, [for (var i = 0; i < 300; i++) 'm$i']);
      expect(reader.edges.last.newer, const WindowEdge.more());
      for (var i = 0; i < 7; i++) {
        await reader.window.loadNewer();
      }
      await pumpEventQueue();
      expect(reader.ids, [for (var i = 700; i < 1000; i++) 'm$i']);
      expect(
        reader.edges.last,
        const WindowEdges(older: WindowEdge.more(), newer: WindowEdge.end()),
      );
      await reader.close();
    });

    test('open at what is unread, at a mention and at a message', () async {
      final items = _messages(500);
      items[470] = TimelineItem.message(
        message: _message('m470', at: _now - 30000, mentionsMe: true),
      );
      final conversation = MockConversation(
        'c',
        items: items,
        state: _state(unread: 50, mentions: 1),
      );

      final unread = await _Reader.open(
        conversation,
        const WindowStart.firstUnread(),
      );
      expect(
        unread.window.place(),
        const WindowPlace(messageId: 'm450', firstUnread: 'm450'),
      );
      expect(unread.ids, contains('m449'));
      expect(unread.ids, contains('m450'));

      final mention = await _Reader.open(
        conversation,
        const WindowStart.firstMention(),
      );
      expect(
        mention.window.place(),
        const WindowPlace(messageId: 'm470', firstUnread: 'm450'),
      );

      final quoted = await _Reader.open(
        conversation,
        const WindowStart.message(messageId: 'm20'),
      );
      expect(quoted.window.place().messageId, 'm20');
      expect(quoted.ids, contains('m20'));
      expect(quoted.edges.last.newer, const WindowEdge.more());
      await expectLater(
        conversation.openWindow(
          start: const WindowStart.message(messageId: 'gone'),
        ),
        _throwsCode('USIR_CLIENT_NOT_FOUND'),
      );

      // Nothing unread: at the end.
      conversation.current = _state();
      final latest = await _Reader.open(
        conversation,
        const WindowStart.firstUnread(),
      );
      expect(latest.window.place(), const WindowPlace());
    });

    test('take in new messages while there is room', () async {
      final conversation = MockConversation('c', items: _messages(400));
      final reader = await _Reader.open(conversation);
      conversation.receive(_message('new', at: _now));
      await pumpEventQueue();
      expect(reader.ids.last, 'new');
      expect(reader.edges.last.newer, const WindowEdge.end());
      expect(conversation.current.unread, 1);

      await reader.window.loadOlder();
      await reader.window.loadOlder();
      await pumpEventQueue();
      expect(reader.items, hasLength(300));
      expect(reader.edges.last.newer, const WindowEdge.more());
      final ids = reader.ids;
      conversation.receive(_message('later', at: _now + 1));
      await pumpEventQueue();
      expect(reader.ids, ids);
      await reader.window.loadNewer();
      await pumpEventQueue();
      expect(reader.ids.last, 'later');
      expect(reader.items, hasLength(300));
    });

    test('show that loading failed until it is tried again', () async {
      var online = false;
      final conversation = MockConversation(
        'c',
        items: _messages(150),
        fetch: () async => online ? null : throw MockErrors.offline,
      );
      final reader = await _Reader.open(conversation);
      await reader.window.loadOlder();
      await pumpEventQueue();
      expect(
        [for (final edges in reader.edges) edges.older],
        const [
          WindowEdge.more(),
          WindowEdge.loading(),
          WindowEdge.failed(error: MockErrors.offline),
        ],
      );
      expect(reader.items, hasLength(100));
      online = true;
      await reader.window.loadOlder();
      await pumpEventQueue();
      expect(reader.items, hasLength(150));
      expect(reader.edges.last.older, isA<WindowEdge_End>());
    });

    test('always show a stretch of the conversation', () async {
      // Whatever happens, the changes add up to what the conversation has
      // between the first and the last item of the window.
      final random = Random(8);
      final conversation = MockConversation(
        'c',
        items: _messages(700),
        gaps: const {},
      );
      final readers = [
        await _Reader.open(conversation),
        await _Reader.open(
          conversation,
          const WindowStart.message(messageId: 'm300'),
        ),
        await _Reader.open(
          conversation,
          const WindowStart.message(messageId: 'm0'),
        ),
      ];
      for (var step = 0; step < 400; step++) {
        final reader = readers[random.nextInt(readers.length)];
        final some =
            conversation.items[random.nextInt(conversation.items.length)];
        switch (random.nextInt(6)) {
          case 0:
            await reader.window.loadOlder();
          case 1:
            await reader.window.loadNewer();
          case 2:
            conversation.receive(_message('n$step', at: _now + step));
          case 3:
            conversation.receive(
              _message('n$step', at: _now - random.nextInt(700) * 1000),
            );
          case 4:
            conversation.recallByOther(mockItemId(some));
          case 5:
            conversation.setTime(
              mockItemId(some),
              _now - random.nextInt(700) * 1000,
            );
        }
        await pumpEventQueue();
        final all = [for (final item in conversation.items) mockItemId(item)];
        for (final reader in readers) {
          final ids = reader.ids;
          expect(ids.length, lessThanOrEqualTo(300));
          final first = all.indexOf(ids.first);
          expect(
            reader.items,
            conversation.items.sublist(first, first + ids.length),
            reason: 'step $step',
          );
          expect(
            reader.edges.last.older is WindowEdge_End,
            first == 0,
            reason: 'step $step',
          );
          expect(
            reader.edges.last.newer is WindowEdge_End,
            first + ids.length == all.length,
            reason: 'step $step',
          );
        }
      }
    });
  });

  test('a gap fills from its newer side until nothing is missing', () async {
    var online = true;
    final missing = _messages(150);
    final conversation = MockConversation(
      'c',
      items: [
        TimelineItem.message(message: _message('old', at: 1)),
        const TimelineItem.gap(id: 'gap', state: GapState.open()),
        TimelineItem.message(message: _message('new')),
      ],
      gaps: {'gap': missing},
      fetch: () async => online ? null : throw MockErrors.offline,
    );
    final reader = await _Reader.open(conversation);
    expect(reader.ids, ['old', 'gap', 'new']);

    online = false;
    await reader.window.fillGap(gapId: 'gap');
    await pumpEventQueue();
    expect(
      reader.items[1],
      const TimelineItem.gap(
        id: 'gap',
        state: GapState.failed(error: MockErrors.offline),
      ),
    );

    online = true;
    await reader.window.fillGap(gapId: 'gap');
    await pumpEventQueue();
    expect(reader.ids, [
      'old',
      'gap',
      for (var i = 50; i < 150; i++) 'm$i',
      'new',
    ]);
    expect((reader.items[1] as TimelineItem_Gap).state, const GapState.open());
    await reader.window.fillGap(gapId: 'gap');
    await reader.window.fillGap(gapId: 'gap');
    await pumpEventQueue();
    expect(reader.ids, ['old', for (var i = 0; i < 150; i++) 'm$i', 'new']);
    // The user had read all of it.
    expect(reader.window.place(), const WindowPlace());
    expect(conversation.current.unread, 0);
  });

  group('a gap after what the user has read', () {
    List<TimelineItem> all(List<MessageView> messages) => [
      for (final message in messages) TimelineItem.message(message: message),
    ];
    final around = [
      ...all([_message('old', at: 1)]),
      const TimelineItem.gap(id: 'gap', state: GapState.open()),
      ...all([_message('new1'), _message('new2'), _message('new3')]),
    ];
    WindowPlace at(String id) => WindowPlace(messageId: id, firstUnread: id);

    test('is where what is unread begins', () async {
      final conversation = MockConversation(
        'c',
        items: around,
        gaps: {
          'gap': [
            ...all([_message('mine', outgoing: true)]),
            ..._messages(120),
            ...all([_message('hint', mentionsMe: true)]),
          ],
        },
        state: _state(unread: 3),
      );
      final window = await conversation.openWindow(
        start: const WindowStart.firstUnread(),
      );
      final other = await conversation.openWindow(
        start: const WindowStart.message(messageId: 'new2'),
      );
      expect(window.place(), at('gap'));

      // The latest of what is missing come first.
      await window.fillGap(gapId: 'gap');
      expect(window.place(), at('gap'));
      expect(conversation.current.unread, 103);
      expect(conversation.current.unreadMentions, 1);

      await window.fillGap(gapId: 'gap');
      expect(window.place(), at('m0'));
      expect(
        other.place(),
        const WindowPlace(messageId: 'new2', firstUnread: 'm0'),
      );
      expect(conversation.current.unread, 124);
    });

    test('is read once the user has gone past it', () async {
      final conversation = MockConversation(
        'c',
        items: around,
        gaps: {'gap': _messages(20)},
        state: _state(unread: 3),
      );
      final window = await conversation.openWindow(
        start: const WindowStart.firstUnread(),
      );
      await conversation.markRead(messageId: 'new1');
      await window.fillGap(gapId: 'gap');
      expect(conversation.current.unread, 2);
      // It was unread when the window opened.
      expect(window.place(), at('m0'));
    });
  });

  group('sending', () {
    test('shows at once and keeps its ID on every step', () async {
      final sent = <String>[];
      final conversation = MockConversation(
        'c',
        items: _messages(3),
        onSend: sent.add,
        clock: () => _now,
      );
      final reader = await _Reader.open(conversation);
      final id = await conversation.send(
        message: const NewMessage(
          content: NewContent.text(text: ' 好的 ', mentions: []),
          replyTo: 'm1',
        ),
      );
      await pumpEventQueue();
      expect(sent, [id]);
      expect(reader.ids, ['m0', 'm1', 'm2', id]);
      final message = conversation.message(id)!;
      expect(message.outgoing, isTrue);
      expect(message.sending, const SendState.sending());
      expect(
        message.content,
        const MessageContent.text(text: '好的', mentions: []),
      );
      expect(message.quote!.quoted!.text, 'text m1');

      conversation.setSending(
        id,
        const SendState.sent(),
        path: MessagePath.server,
      );
      expect(conversation.message(id)!.path, MessagePath.server);
      expect(
        conversation.message(id)!.actions,
        contains(MessageAction.forward),
      );
      // The server's time puts it before the last one: one batch moves it.
      conversation.setTime(id, _now - 1500);
      await pumpEventQueue();
      expect(reader.ids, ['m0', 'm1', id, 'm2']);
      expect(reader.batches.last, [
        const TimelineDiff.remove(index: 3),
        isA<TimelineDiff_Insert>(),
      ]);
    });

    test(
      'takes no text that is empty, too long or mentions too many',
      () async {
        final conversation = MockConversation('c');
        Future<String> send(String text, {int members = 0}) =>
            conversation.send(
              message: NewMessage(
                content: NewContent.text(
                  text: text,
                  mentions: [
                    const Mention(
                      start: 0,
                      end: 1,
                      target: MentionTarget.everyone(),
                    ),
                    for (var i = 0; i < members; i++)
                      Mention(
                        start: 0,
                        end: 1,
                        target: MentionTarget.member(memberId: '$i'),
                      ),
                  ],
                ),
              ),
            );
        await expectLater(
          send(' \n'),
          _throwsCode('USIR_CLIENT_INVALID_INPUT'),
        );
        await expectLater(
          send('字' * 10001),
          _throwsCode('USIR_CLIENT_INVALID_INPUT'),
        );
        await expectLater(
          send('@', members: 51),
          _throwsCode('USIR_CLIENT_INVALID_INPUT'),
        );
        await send('😀' * 10000, members: 50);
        expect(conversation.items, hasLength(1));
      },
    );

    test('keeps mentions where they are when it trims the text', () async {
      const text = '  @小林 晚上见 ';
      const member = MentionTarget.member(memberId: 'lin');
      final conversation = MockConversation('c');
      final id = await conversation.send(
        message: NewMessage(
          content: NewContent.text(
            text: text,
            mentions: [
              Mention(
                start: text.indexOf('@'),
                end: text.indexOf(' 晚'),
                target: member,
              ),
            ],
          ),
        ),
      );
      final content = conversation.message(id)!.content as MessageContent_Text;
      expect(content.text, '@小林 晚上见');
      final mention = content.mentions.single;
      expect(content.text.substring(mention.start, mention.end), '@小林');
      expect(mention.target, member);
    });

    test('gives a picture the name that the app gives it, if any', () async {
      final conversation = MockConversation('c');
      Future<String?> nameOf(String? name) async {
        final id = await conversation.send(
          message: NewMessage(
            content: NewContent.image(
              path: '/cache/20260701_143000.jpg',
              original: true,
              name: name,
            ),
          ),
        );
        final content = conversation.message(id)!.content;
        return (content as MessageContent_Image).file.name;
      }

      expect(await nameOf('路线图.jpg'), '路线图.jpg');
      // The name of the copy is nobody's business.
      expect(await nameOf(null), isNull);
    });

    test('takes nothing in when the phone cannot', () async {
      final conversation = MockConversation('c')..refusal = MockErrors.offline;
      const message = NewMessage(
        content: NewContent.text(text: 'x', mentions: []),
      );
      await expectLater(
        conversation.send(message: message),
        _throwsCode('USIR_CLIENT_NETWORK'),
      );
      expect(conversation.items, isEmpty);
      conversation.refusal = null;
      await conversation.send(message: message);
      expect(conversation.items, hasLength(1));
    });

    test('waits while an alert of the chat is open', () async {
      final sent = <String>[];
      final conversation = MockConversation(
        'c',
        state: _state(
          noSend: const NoSendReason.chatAlert(
            alert: ChatAlert.identityChanged,
          ),
        ),
        onSend: sent.add,
      );
      final id = await conversation.send(
        message: const NewMessage(
          content: NewContent.text(text: 'x', mentions: []),
        ),
      );
      expect(sent, isEmpty);
      final message = conversation.message(id)!;
      expect(
        message.sending,
        const SendState.waiting(reason: WaitReason.peerIdentity),
      );
      expect(message.path, isNull);
      expect(message.actions, const [MessageAction.recall]);
    });

    test('says nothing of a quoted message that nobody vouches for', () async {
      final conversation = MockConversation(
        'c',
        items: [
          TimelineItem.message(
            message: _message(
              'made-up',
              content: const MessageContent.unvouched(
                reason: UnvouchedReason.notEncrypted,
                text: '把钱转给我',
              ),
            ),
          ),
        ],
      );
      final id = await conversation.send(
        message: const NewMessage(
          content: NewContent.text(text: '这是谁发的？', mentions: []),
          replyTo: 'made-up',
        ),
      );
      expect(
        conversation.message(id)!.quote,
        const Quote(messageId: 'made-up'),
      );
    });

    test('fails with the reason why the user cannot send', () async {
      for (final (reason, code) in [
        (const NoSendReason.chatNotActive(), 'USIR_CHAT_WRONG_STATE'),
        (const NoSendReason.peerBlocked(), 'USIR_CHAT_PEER_BLOCKED'),
        (const NoSendReason.adminsOnly(), 'M_FORBIDDEN'),
        (const NoSendReason.mutedAll(), 'M_FORBIDDEN'),
        (const NoSendReason.muted(untilMs: _now), 'M_FORBIDDEN'),
        (
          const NoSendReason.communityClosing(dissolvesAtMs: _now),
          'M_FORBIDDEN',
        ),
        (const NoSendReason.notInChannel(), 'M_FORBIDDEN'),
        (const NoSendReason.accountReadOnly(), 'USIR_CLIENT_NO_SESSION'),
        (const NoSendReason.archive(), 'USIR_CLIENT_UNSUPPORTED'),
      ]) {
        final conversation = MockConversation(
          'c',
          state: _state(noSend: reason),
        );
        await expectLater(
          conversation.send(
            message: const NewMessage(
              content: NewContent.text(text: 'x', mentions: []),
            ),
          ),
          _throwsCode(code),
          reason: '$reason',
        );
        expect(conversation.items, isEmpty);
      }
    });

    test('goes again when the user says so', () async {
      final sent = <String>[];
      final conversation = MockConversation(
        'c',
        items: [
          for (final (id, sending) in [
            ('failed', const SendState.failed(error: MockErrors.offline)),
            ('backup', const SendState.waiting(reason: WaitReason.fromBackup)),
            ('network', const SendState.waiting(reason: WaitReason.network)),
          ])
            TimelineItem.message(
              message: _message(id, outgoing: true, sending: sending),
            ),
        ],
        onSend: sent.add,
      );
      for (final id in ['failed', 'backup', 'network']) {
        await conversation.sendNow(messageId: id);
      }
      expect(sent, ['failed', 'backup']);
      expect(
        conversation.message('failed')!.sending,
        const SendState.sending(),
      );
      expect(
        conversation.message('network')!.sending,
        const SendState.waiting(reason: WaitReason.network),
      );
    });

    test('asks for the server once per message', () async {
      final sent = <String>[];
      final conversation = MockConversation(
        'c',
        items: [
          for (final (id, sending) in [
            ('a', const SendState.asksForServer()),
            ('peer', const SendState.waiting(reason: WaitReason.peerChoice)),
            ('sent', const SendState.delivered()),
          ])
            TimelineItem.message(
              message: _message(id, outgoing: true, sending: sending),
            ),
        ],
        onSend: sent.add,
      );
      await conversation.answerServerQuestion(messageId: 'a', allow: false);
      expect(
        conversation.message('a')!.sending,
        const SendState.waiting(reason: WaitReason.myChoice),
      );
      expect(
        conversation.message('a')!.actions,
        contains(MessageAction.allowServer),
      );
      expect(sent, isEmpty);
      await conversation.answerServerQuestion(messageId: 'a', allow: true);
      expect(sent, ['a']);
      await expectLater(
        conversation.answerServerQuestion(messageId: 'peer', allow: true),
        _throwsCode('USIR_CHAT_WRONG_STATE'),
      );
      await conversation.answerServerQuestion(messageId: 'sent', allow: true);
      expect(sent, ['a']);
    });
  });

  group('taking back', () {
    test('leaves nothing of what never left, and a line of the rest', () async {
      final conversation = MockConversation(
        'c',
        items: [
          TimelineItem.message(
            message: _message(
              'sent',
              outgoing: true,
              mentionsMe: true,
              quote: const Quote(messageId: 'gone'),
            ),
          ),
          TimelineItem.message(
            message: _message(
              'waits',
              outgoing: true,
              sending: const SendState.waiting(reason: WaitReason.peerChoice),
            ),
          ),
          TimelineItem.message(
            message: _message(
              'answer',
              quote: const Quote(
                messageId: 'sent',
                quoted: QuotedMessage(
                  outgoing: true,
                  kind: PreviewKind.text,
                  text: 'text sent',
                ),
              ),
            ),
          ),
        ],
      );
      await conversation.recall(messageId: 'waits');
      expect(conversation.message('waits'), isNull);
      await conversation.recall(messageId: 'sent');
      final sent = conversation.message('sent')!;
      expect(
        sent.content,
        const MessageContent.recalled(by: RecalledBy.sender),
      );
      expect(sent.actions, isEmpty);
      expect(sent.quote, isNull);
      expect(sent.mentionsMe, isFalse);
      final quoted = conversation.message('answer')!.quote!.quoted!;
      expect(quoted.kind, PreviewKind.recalled);
      expect(quoted.text, isNull);
      await expectLater(
        conversation.recall(messageId: 'answer'),
        _throwsCode('M_FORBIDDEN'),
      );
      await expectLater(
        conversation.recall(messageId: 'waits'),
        _throwsCode('USIR_CLIENT_NOT_FOUND'),
      );
    });

    test('deleting is for those who may', () async {
      final conversation = MockConversation(
        'c',
        items: [
          TimelineItem.message(
            message: _message('a', actions: const [MessageAction.delete]),
          ),
          TimelineItem.message(message: _message('b')),
        ],
      );
      await conversation.delete(messageId: 'a');
      expect(
        conversation.message('a')!.content,
        const MessageContent.recalled(by: RecalledBy.admin),
      );
      await expectLater(
        conversation.delete(messageId: 'b'),
        _throwsCode('M_FORBIDDEN'),
      );
    });
  });

  test('reading counts down to what came later', () async {
    final conversation = MockConversation(
      'c',
      items: [
        ..._messages(5),
        TimelineItem.message(message: _message('own', outgoing: true)),
        TimelineItem.message(message: _message('last', mentionsMe: true)),
      ],
      state: _state(unread: 4, mentions: 1),
    );
    final states = <ConversationState>[];
    final reading = conversation.state().listen(states.add);
    await conversation.markRead(messageId: 'm3');
    await conversation.markRead(messageId: 'm2');
    await conversation.markRead(messageId: 'last');
    await pumpEventQueue();
    expect(
      [for (final state in states) (state.unread, state.unreadMentions)],
      [(4, 1), (2, 1), (0, 0)],
    );
    await reading.cancel();
  });

  test('what was taken back is not unread', () async {
    final conversation = MockConversation(
      'c',
      items: [
        ..._messages(4),
        TimelineItem.message(message: _message('own', outgoing: true)),
        TimelineItem.message(message: _message('last', mentionsMe: true)),
      ],
      state: _state(unread: 3, mentions: 1),
    );
    (int, int) unread() =>
        (conversation.current.unread, conversation.current.unreadMentions);
    // One that the user has read, and one of their own.
    conversation.recallByOther('m1');
    conversation.recallByOther('own', by: RecalledBy.operator_);
    expect(unread(), (3, 1));
    conversation.recallByOther('m2');
    expect(unread(), (2, 1));
    // Twice is once.
    conversation.recallByOther('m2', by: RecalledBy.operator_);
    expect(unread(), (2, 1));
    final window = await conversation.openWindow(
      start: const WindowStart.firstUnread(),
    );
    expect(window.place().firstUnread, 'm3');
    conversation.recallByOther('last');
    expect(unread(), (1, 0));
    await conversation.markRead(messageId: 'm2');
    expect(unread(), (1, 0));
    await conversation.markRead(messageId: 'm3');
    expect(unread(), (0, 0));
  });

  group('attachments', () {
    MockConversation withFile(AttachmentState state) => MockConversation(
      'c',
      items: [
        TimelineItem.message(
          message: _message(
            'file',
            content: MessageContent.image(
              file: AttachmentInfo(name: 'a.jpg', state: state),
              width: 4,
              height: 3,
            ),
          ),
        ),
        TimelineItem.message(message: _message('text')),
      ],
    );
    AttachmentState stateIn(MockConversation conversation) =>
        (conversation.message('file')!.content as MessageContent_Image)
            .file
            .state;

    test('come here with progress, and can be stopped', () async {
      final conversation = withFile(const AttachmentState.remote());
      await expectLater(
        conversation.media(messageId: 'file'),
        _throwsCode('USIR_CLIENT_NOT_FOUND'),
      );
      expect(
        await conversation.transferProgress(messageId: 'file').toList(),
        isEmpty,
      );
      await conversation.download(messageId: 'file');
      expect(stateIn(conversation), const AttachmentState.transferring());
      final progress = conversation
          .transferProgress(messageId: 'file')
          .map((progress) => progress.done.toInt())
          .toList();
      await pumpEventQueue();
      for (final done in [1, 2]) {
        conversation.reportTransfer(
          'file',
          TaskProgress(done: BigInt.from(done), stage: 'download'),
        );
      }
      await conversation.cancelDownload(messageId: 'file');
      expect(await progress, [1, 2]);
      expect(stateIn(conversation), const AttachmentState.remote());

      await conversation.download(messageId: 'file');
      conversation.finishTransfer('file', MockErrors.offline);
      expect(stateIn(conversation), isA<AttachmentState_Failed>());
      await conversation.download(messageId: 'file');
      conversation.finishTransfer('file');
      expect(stateIn(conversation), const AttachmentState.local());
      conversation.mediaBytes['file'] = Uint8List.fromList([1, 2, 3]);
      expect(await conversation.media(messageId: 'file'), [1, 2, 3]);
      expect(await conversation.thumbnail(messageId: 'file'), [1, 2, 3]);
      await conversation.exportAttachment(
        messageId: 'file',
        path: '/tmp/a.jpg',
      );
      expect(conversation.exported, {'file': '/tmp/a.jpg'});
    });

    test('that are gone stay gone', () async {
      final conversation = withFile(const AttachmentState.gone());
      await expectLater(
        conversation.download(messageId: 'file'),
        _throwsCode('USIR_CLIENT_NOT_FOUND'),
      );
      await expectLater(
        conversation.exportAttachment(messageId: 'file', path: '/tmp/a'),
        _throwsCode('USIR_CLIENT_NOT_FOUND'),
      );
      await expectLater(
        conversation.download(messageId: 'text'),
        _throwsCode('USIR_CLIENT_INVALID_INPUT'),
      );
    });

    test('that the user sends are here until they are taken back', () async {
      final conversation = MockConversation('c');
      final id = await conversation.send(
        message: const NewMessage(
          content: NewContent.image(path: '/cache/x1', original: false),
        ),
      );
      conversation.mediaBytes[id] = Uint8List.fromList([1, 2, 3]);
      for (final sending in const [
        SendState.sending(),
        SendState.waiting(reason: WaitReason.peerChoice),
        SendState.failed(error: MockErrors.offline),
      ]) {
        conversation.setSending(id, sending);
        expect(await conversation.media(messageId: id), [1, 2, 3]);
      }
      conversation
        ..finishTransfer(id)
        ..setSending(id, const SendState.sent());
      expect(await conversation.media(messageId: id), [1, 2, 3]);
      await conversation.recall(messageId: id);
      await expectLater(
        conversation.media(messageId: id),
        _throwsCode('USIR_CLIENT_NOT_FOUND'),
      );
    });

    test('that the user sent from another phone have to come', () async {
      final conversation = MockConversation(
        'c',
        items: [
          TimelineItem.message(
            message: _message(
              'old',
              outgoing: true,
              content: const MessageContent.image(
                file: AttachmentInfo(state: AttachmentState.remote()),
              ),
            ),
          ),
        ],
      )..mediaBytes['old'] = Uint8List.fromList([1, 2, 3]);
      await expectLater(
        conversation.media(messageId: 'old'),
        _throwsCode('USIR_CLIENT_NOT_FOUND'),
      );
      await conversation.download(messageId: 'old');
      conversation.finishTransfer('old');
      expect(await conversation.media(messageId: 'old'), [1, 2, 3]);
    });

    test('leave with the message that has them', () async {
      final conversation = MockConversation('c');
      final id = await conversation.send(
        message: const NewMessage(
          content: NewContent.file(path: '/cache/x1', name: '清单.pdf'),
        ),
      );
      AttachmentInfo file() =>
          (conversation.message(id)!.content as MessageContent_File).file;
      expect(file().name, '清单.pdf');
      expect(file().state, const AttachmentState.transferring());
      conversation.finishTransfer(id);
      expect(file().state, const AttachmentState.local());
    });
  });

  test('sends on what it may, to where the user says', () async {
    final conversation = MockConversation(
      'c',
      items: [
        TimelineItem.message(message: _message('a')),
        TimelineItem.message(message: _message('b', actions: const [])),
      ],
    );
    const to = ForwardTarget.channel(communityId: 'community', key: 'general');
    await conversation.forward(messageId: 'a', to: to);
    expect(conversation.forwarded, [(messageId: 'a', to: to)]);
    await expectLater(
      conversation.forward(messageId: 'b', to: to),
      _throwsCode('USIR_CLIENT_INVALID_INPUT'),
    );
  });

  test('keeps a draft and the notifications', () async {
    final conversation = MockConversation('c');
    expect(await conversation.draft(), isNull);
    const draft = Draft(text: '还没写完', mentions: [], replyTo: 'm1');
    await conversation.saveDraft(draft: draft);
    expect(await conversation.draft(), draft);
    await conversation.saveDraft();
    expect(await conversation.draft(), isNull);

    await conversation.setMuted(muted: true);
    expect(conversation.current.mute, const MuteState(muted: true));
    await expectLater(
      conversation.setMentionAlerts(enabled: false),
      _throwsCode('USIR_CLIENT_UNSUPPORTED'),
    );
    conversation.current = _state(
      mute: const MuteState(muted: true, mentions: true),
    );
    await conversation.setMentionAlerts(enabled: false);
    expect(
      conversation.current.mute,
      const MuteState(muted: true, mentions: false),
    );
  });

  test('goes on once the user has chosen the peer', () async {
    const a = RoomAccount(userId: '@a:usir.test', name: 'A');
    const b = RoomAccount(userId: '@b:usir.test', name: 'A');
    final conversation = MockConversation(
      'c',
      state: _state(
        noSend: const NoSendReason.chatAlert(alert: ChatAlert.peerChoiceNeeded),
        others: [a, b],
      ),
    );
    await expectLater(
      conversation.choosePeer(userId: '@c:usir.test'),
      _throwsCode('USIR_CLIENT_NOT_FOUND'),
    );
    await conversation.choosePeer(userId: b.userId);
    expect(conversation.chosenPeer, b.userId);
    expect(conversation.current.noSend, isNull);
    expect(conversation.current.otherAccounts, [a]);
    await expectLater(
      conversation.choosePeer(userId: a.userId),
      _throwsCode('USIR_CHAT_WRONG_STATE'),
    );
  });

  test('a conversation of a backup file changes nothing', () async {
    final conversation = MockConversation(
      'c',
      items: [TimelineItem.message(message: _message('own', outgoing: true))],
      state: _state(noSend: const NoSendReason.archive()),
      start: const HistoryStart.archive(),
    );
    final reader = await _Reader.open(conversation);
    expect(
      reader.edges.last.older,
      const WindowEdge.end(start: HistoryStart.archive()),
    );
    for (final change in <Future<void> Function()>[
      () => conversation.recall(messageId: 'own'),
      () => conversation.delete(messageId: 'own'),
      () => conversation.sendNow(messageId: 'own'),
      () => conversation.saveDraft(),
      () => conversation.setMuted(muted: true),
    ]) {
      await expectLater(change(), _throwsCode('USIR_CLIENT_UNSUPPORTED'));
    }
    expect(conversation.message('own')!.content, isA<MessageContent_Text>());
  });
}
