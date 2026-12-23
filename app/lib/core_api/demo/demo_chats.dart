// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:clock/clock.dart';

import '../generated/api/chats.dart';
import '../generated/api/conversation.dart';
import '../mock/mock_chats.dart';
import '../mock/mock_conversation.dart';
import 'demo_communities.dart';
import 'demo_people.dart';

/// The private chats of the demo data: every state, every kind of latest
/// message on every way it can travel, and every alert. What the user sends
/// goes to each peer in another way.
MockChatsApi demoChatsApi() {
  final list = demoChats();
  final chats = MockChatsApi(
    userId: DemoPerson.me.id,
    chats: list,
    peers: {'demo-chat-hemiao': DemoPerson.hemiao.id},
    names: {
      for (final person in DemoPerson.values) person.id: ?person.nickname,
    },
    members: {
      for (final person in DemoPerson.values)
        (DemoCommunity.hiking.id, demoHandle(person)): MockMember(
          userId: person.id,
          name: person.nickname,
        ),
    },
    requestsLeft: 20,
    clock: _now,
  );
  for (final chat in list) {
    if (chat.state == ChatState.active || chat.state == ChatState.peerLeft) {
      final sent = <String>{};
      chats.conversations[chat.chatId] = _conversation(chat)
        ..onSend = (messageId) =>
            _deliver(chats, chat, messageId, again: !sent.add(messageId));
    }
  }
  return chats;
}

int _now() => clock.now().millisecondsSinceEpoch;

/// The list of [demoChatsApi], the latest first.
List<ChatSummary> demoChats() => [
  _chat(
    DemoPerson.yuan,
    _message('那就周六早上七点，南门集合。', const Duration(minutes: 3)),
    unread: 2,
  ),
  // Through a member list: without the account until it is accepted.
  ChatSummary(
    chatId: 'demo-chat-hemiao',
    peerName: DemoPerson.hemiao.nickname,
    state: ChatState.incoming,
    request: ChatRequest(
      note: '你好，我是周末爬山群里的何苗，想问一下新手适合走哪条路线。',
      sourceCommunityId: DemoCommunity.hiking.id,
      sentAtMs: demoTime(const Duration(minutes: 12)),
    ),
    unreadCount: 0,
    muted: false,
    blocked: false,
    alerts: const [],
  ),
  _chat(
    DemoPerson.ada,
    _message(
      null,
      const Duration(minutes: 48),
      kind: PreviewKind.image,
      path: MessagePath.relayed,
    ),
    unread: 1,
  ),
  // Waits on this phone until the peer is online.
  _chat(
    DemoPerson.shuqing,
    _message(
      '资料放在老地方了，你到了说一声。',
      const Duration(hours: 2),
      outgoing: true,
      path: null,
    ),
  ),
  _chat(
    DemoPerson.gu,
    _message(
      '装备清单.xlsx',
      const Duration(hours: 5),
      kind: PreviewKind.file,
      path: MessagePath.server,
    ),
    unread: 128,
    muted: true,
  ),
  _chat(
    DemoPerson.fangxiao,
    _message('我换了一部手机。', const Duration(days: 1)),
    alerts: const [ChatAlert.identityChanged],
  ),
  ChatSummary(
    chatId: 'demo-chat-tomas',
    peerName: DemoPerson.tomas.nickname,
    peerUserId: DemoPerson.tomas.id,
    state: ChatState.requested,
    request: ChatRequest(
      note: 'Hi Tomás, Ada gave me your link.',
      sentAtMs: demoTime(const Duration(days: 1, hours: 3)),
    ),
    unreadCount: 0,
    muted: false,
    blocked: false,
    alerts: const [],
  ),
  _chat(
    DemoPerson.jiaming,
    _message(
      null,
      const Duration(days: 2),
      kind: PreviewKind.voice,
      outgoing: true,
      path: MessagePath.server,
    ),
  ),
  _chat(
    DemoPerson.mika,
    _message(
      null,
      const Duration(days: 2, hours: 6),
      kind: PreviewKind.video,
      path: MessagePath.relayed,
    ),
    alerts: const [ChatAlert.extraAccount],
  ),
  _chat(
    DemoPerson.qiao,
    _message('好的', const Duration(days: 3), outgoing: true),
    alerts: const [ChatAlert.identityRefused],
  ),
  _chat(
    DemoPerson.songci,
    _message(null, const Duration(days: 4), kind: PreviewKind.recalled),
    alerts: const [ChatAlert.identityUpdating],
  ),
  _chat(
    DemoPerson.zhiyuan,
    _message('下次再聊。', const Duration(days: 8), path: MessagePath.server),
    state: ChatState.peerLeft,
  ),
  _chat(
    DemoPerson.yelan,
    _message(null, const Duration(days: 20), kind: PreviewKind.unknown),
    blocked: true,
  ),
  ChatSummary(
    chatId: 'demo-chat-noor',
    peerName: DemoPerson.noor.nickname,
    peerUserId: DemoPerson.noor.id,
    state: ChatState.declined,
    request: ChatRequest(sentAtMs: demoTime(const Duration(days: 31))),
    unreadCount: 0,
    muted: false,
    blocked: false,
    alerts: const [],
  ),
  // Two that came back from the server without the phone's own records.
  _chat(
    DemoPerson.xiaotang,
    _message('收到', const Duration(days: 40), path: MessagePath.server),
    alerts: const [ChatAlert.peerUnconfirmed],
  ),
  _chat(DemoPerson.nameless, null, alerts: const [ChatAlert.peerChoiceNeeded]),
];

ChatSummary _chat(
  DemoPerson peer,
  ChatPreview? last, {
  ChatState state = ChatState.active,
  int unread = 0,
  bool muted = false,
  bool blocked = false,
  List<ChatAlert> alerts = const [],
}) => ChatSummary(
  chatId: 'demo-chat-${peer.name}',
  peerName: peer.nickname,
  peerUserId: peer.id,
  state: state,
  lastMessage: last,
  unreadCount: unread,
  muted: muted,
  blocked: blocked,
  alerts: alerts,
);

ChatPreview _message(
  String? text,
  Duration ago, {
  PreviewKind kind = PreviewKind.text,
  bool outgoing = false,
  MessagePath? path = MessagePath.direct,
}) => ChatPreview(
  kind: kind,
  text: text,
  outgoing: outgoing,
  sentAtMs: demoTime(ago),
  path: path,
);

// The messages.

/// The messages of [chat]: some from before, and what the list shows as the
/// latest one.
MockConversation _conversation(ChatSummary chat) {
  final person = DemoPerson.values.firstWhere((p) => p.id == chat.peerUserId);
  final (start, earlier) = switch (person) {
    // Came back from the server, which keeps messages for some time.
    DemoPerson.xiaotang => (const HistoryStart.deleted(), <_Said>[]),
    DemoPerson.nameless => (const HistoryStart.beginning(), <_Said>[]),
    _ => (const HistoryStart.beginning(), _earlier(person)),
  };
  final latest = _latest(chat.lastMessage);
  final messages = <MessageView>[];
  for (final (index, said) in [...earlier, ?latest].indexed) {
    messages.add(
      said.message(
        '${chat.chatId}-$index',
        answers: switch (said.answers) {
          null => null,
          final back => messages[index - back],
        },
      ),
    );
  }
  final started = messages.firstOrNull?.sentAtMs;
  final conversation = MockConversation(
    chat.chatId,
    items: [
      if (started != null && start is HistoryStart_Beginning)
        TimelineItem.note(
          id: 'started',
          atMs: started - 60000,
          note: const TimelineNote.chatStarted(),
        ),
      for (final message in messages) TimelineItem.message(message: message),
      if (chat.state == ChatState.peerLeft)
        TimelineItem.note(
          id: 'left',
          atMs: messages.last.sentAtMs + 60000,
          note: const TimelineNote.peerLeft(),
        ),
    ],
    start: start,
    state: ConversationState(
      unread: chat.unreadCount,
      unreadMentions: 0,
      mute: MuteState(muted: chat.muted),
      mayMentionEveryone: false,
      otherAccounts: [
        for (final alert in chat.alerts)
          if (alert == ChatAlert.extraAccount)
            RoomAccount(userId: DemoPerson.noor.id, name: 'Noor')
          else if (alert == ChatAlert.peerChoiceNeeded) ...[
            RoomAccount(userId: DemoPerson.nameless.id),
            RoomAccount(userId: DemoPerson.noor.id, name: 'Noor'),
          ],
      ],
    ),
    clock: _now,
  );
  for (final message in messages) {
    if (message.content is MessageContent_Image) {
      conversation.thumbnailBytes[message.messageId] = demoPicture;
      conversation.mediaBytes[message.messageId] = demoPicture;
    }
  }
  return conversation;
}

/// What was said before the latest message, the oldest first.
List<_Said> _earlier(DemoPerson person) => switch (person) {
  DemoPerson.yuan => [
    const _Said(
      '你好，我是周予安，上次爬山走在你后面的那个。',
      ago: Duration(days: 12),
      path: MessagePath.server,
    ),
    const _Said(
      '记得，你带了一大壶姜茶。',
      ago: Duration(days: 11, hours: 22),
      mine: true,
      path: MessagePath.server,
    ),
    const _Said('周六想再去一次，你有空吗？', ago: Duration(hours: 18, minutes: 12)),
    const _Said('有空，走哪条线？', ago: Duration(hours: 18, minutes: 10), mine: true),
    _Said.content(_image(), ago: const Duration(hours: 18, minutes: 4)),
    const _Said('上次拍的。这次走北坡，风景更好，路也不难走。', ago: Duration(hours: 18, minutes: 3)),
    const _Said(
      '那我把登山杖也带上。',
      ago: Duration(hours: 2, minutes: 40),
      mine: true,
      path: MessagePath.relayed,
      answers: 1,
    ),
    _Said.content(_voice(seconds: 12), ago: const Duration(minutes: 9)),
    const _Said('老顾也去，他开车。', ago: Duration(minutes: 4)),
  ],
  DemoPerson.ada => [
    const _Said('Did you get the tickets?', ago: Duration(hours: 3)),
    const _Said(
      'Yes, two of them. Row F, right in the middle.',
      ago: Duration(hours: 2, minutes: 50),
      mine: true,
      path: MessagePath.relayed,
    ),
  ],
  DemoPerson.shuqing => const [
    _Said('资料我看完了，明天还你。', ago: Duration(days: 1, hours: 2)),
    _Said('不急，你慢慢看。', ago: Duration(days: 1, hours: 1), mine: true),
  ],
  // Long, to scroll through.
  DemoPerson.gu => [
    const _Said(
      '清单我一条一条发，你对一下。',
      ago: Duration(days: 2),
      path: MessagePath.server,
    ),
    const _Said(
      '好，你发。',
      ago: Duration(days: 1, hours: 23),
      mine: true,
      path: MessagePath.server,
    ),
    for (var number = 1; number <= 240; number++)
      _Said(
        '第 $number 件：${_gear[number % _gear.length]}',
        ago: Duration(days: 1, minutes: 300 - number),
        path: MessagePath.server,
      ),
  ],
  DemoPerson.fangxiao => const [
    _Said('到家了吗？', ago: Duration(days: 1, hours: 4), mine: true),
    _Said('到了，今天谢谢你。', ago: Duration(days: 1, hours: 3)),
  ],
  _ => [
    _Said(
      '你好！',
      ago: const Duration(days: 45),
      mine: person.index.isOdd,
      path: MessagePath.server,
    ),
  ],
};

const _gear = [
  '头灯，备用电池两节',
  '雨衣',
  '急救包，创可贴和绷带都补过了',
  '保温杯',
  '登山杖一对，左边那根的锁扣有点松，出发之前再拧一次',
  '防晒霜',
  '换洗的袜子',
];

/// The latest message as the list has it.
_Said? _latest(ChatPreview? last) {
  if (last == null) return null;
  final text = last.text ?? '';
  return _Said.content(
    switch (last.kind) {
      PreviewKind.text => MessageContent.text(text: text, mentions: const []),
      PreviewKind.image => _image(),
      PreviewKind.voice => _voice(seconds: 7),
      PreviewKind.video => _file('VID_0142.mp4', 'video/mp4', 18400000),
      PreviewKind.file => _file(text, 'application/vnd.ms-excel', 482000),
      PreviewKind.recalled => const MessageContent.recalled(
        by: RecalledBy.sender,
      ),
      PreviewKind.unknown => const MessageContent.unknown(),
    },
    ago: Duration(milliseconds: _now() - last.sentAtMs),
    mine: last.outgoing,
    path: last.path,
  );
}

/// Something that somebody said in a chat.
class _Said {
  const _Said(
    String this.text, {
    required this.ago,
    this.mine = false,
    this.path = MessagePath.direct,
    this.answers,
  }) : _content = null;

  const _Said.content(
    MessageContent this._content, {
    required this.ago,
    this.mine = false,
    this.path = MessagePath.direct,
  }) : text = null,
       answers = null;

  final String? text;
  final MessageContent? _content;

  /// How long ago.
  final Duration ago;

  /// Whether the user said it.
  final bool mine;

  /// How it travelled; null for one that waits on this phone.
  final MessagePath? path;

  /// How many messages before it is the one that it answers.
  final int? answers;

  MessageView message(String id, {MessageView? answers}) {
    final sending = !mine
        ? null
        : path == null
        ? const SendState.waiting(reason: WaitReason.peerChoice)
        : const SendState.delivered();
    return MessageView(
      messageId: id,
      outgoing: mine,
      sentAtMs: demoTime(ago),
      content: _content ?? MessageContent.text(text: text!, mentions: const []),
      quote: answers == null
          ? null
          : Quote(messageId: answers.messageId, quoted: mockQuoted(answers)),
      mentionsMe: false,
      sending: sending,
      path: path,
      actions: sending != null
          ? mockActions(sending)
          : const [
              MessageAction.quote,
              MessageAction.forward,
              MessageAction.report,
            ],
    );
  }
}

MessageContent _image() => MessageContent.image(
  file: AttachmentInfo(
    name: 'IMG_0141.png',
    size: BigInt.from(demoPicture.length),
    mediaType: 'image/png',
    state: const AttachmentState.local(),
  ),
  width: 480,
  height: 360,
);

MessageContent _voice({required int seconds}) => MessageContent.voice(
  file: AttachmentInfo(
    size: BigInt.from(4000 * seconds),
    mediaType: 'audio/ogg',
    state: const AttachmentState.local(),
  ),
  durationMs: seconds * 1000,
  waveform: Uint8List.fromList([
    for (var bar = 0; bar < 60; bar++)
      (30 + 25 * sin(bar / 3) + 30 * sin(bar * bar / 7).abs()).round(),
  ]),
);

MessageContent _file(String name, String mediaType, int size) =>
    MessageContent.file(
      file: AttachmentInfo(
        name: name,
        size: BigInt.from(size),
        mediaType: mediaType,
        state: const AttachmentState.remote(),
      ),
    );

/// What becomes of a message that the user sends in [chat]: each peer stands
/// for another case. [again] says that it went out before, and the user then
/// allowed it to go through the server.
void _deliver(
  MockChatsApi chats,
  ChatSummary chat,
  String messageId, {
  required bool again,
}) {
  final conversation = chats.conversations[chat.chatId]!;
  _showLatest(chats, chat.chatId, conversation);
  Timer(const Duration(milliseconds: 700), () {
    // The user took it back meanwhile.
    if (conversation.message(messageId)?.sending is! SendState_Sending) return;
    final peer = DemoPerson.values.firstWhere((p) => p.id == chat.peerUserId);
    final (sending, path) = switch (peer) {
      DemoPerson.yuan => (const SendState.delivered(), MessagePath.direct),
      DemoPerson.jiaming when !again => (const SendState.asksForServer(), null),
      DemoPerson.gu ||
      DemoPerson.jiaming => (const SendState.sent(), MessagePath.server),
      DemoPerson.shuqing => (
        const SendState.waiting(reason: WaitReason.peerChoice),
        null,
      ),
      _ => (const SendState.delivered(), MessagePath.relayed),
    };
    conversation.setSending(messageId, sending, path: path);
    _showLatest(chats, chat.chatId, conversation);
  });
}

/// The list shows the latest message of [conversation].
void _showLatest(
  MockChatsApi chats,
  String chatId,
  MockConversation conversation,
) {
  final chat = chats.chats.where((chat) => chat.chatId == chatId).firstOrNull;
  // The user deleted it meanwhile.
  if (chat == null) return;
  final latest = conversation.items
      .whereType<TimelineItem_Message>()
      .last
      .message;
  final shown = mockQuoted(latest)!;
  chats.updateChat(
    ChatSummary(
      chatId: chatId,
      peerName: chat.peerName,
      peerUserId: chat.peerUserId,
      state: chat.state,
      request: chat.request,
      lastMessage: ChatPreview(
        kind: shown.kind,
        text: shown.text,
        outgoing: latest.outgoing,
        sentAtMs: latest.sentAtMs,
        path: latest.path,
      ),
      unreadCount: chat.unreadCount,
      muted: chat.muted,
      blocked: chat.blocked,
      alerts: chat.alerts,
    ),
  );
}

/// A picture of a landscape, 480 by 360 pixels, as the bytes of a PNG file.
final Uint8List demoPicture = base64Decode(_demoPicture);
const _demoPicture =
    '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'
    'AAAElFTkSuQmCC';
