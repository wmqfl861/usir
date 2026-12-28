// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:clock/clock.dart';

import '../generated/api/chats.dart';
import '../generated/api/conversation.dart';
import '../mock/mock_chats.dart';
import '../mock/mock_conversation.dart';
import 'demo_communities.dart';
import 'demo_conversations.dart';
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
      for (final community in DemoCommunity.values)
        for (final person in DemoPerson.values)
          (community.id, demoHandle(person)): MockMember(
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
  _chat(
    DemoPerson.nameless,
    null,
    known: false,
    alerts: const [ChatAlert.peerChoiceNeeded],
  ),
];

String _idOf(DemoPerson peer) => 'demo-chat-${peer.name}';

/// The chat with [peer]. The phone only says who that is when it is [known].
ChatSummary _chat(
  DemoPerson peer,
  ChatPreview? last, {
  ChatState state = ChatState.active,
  int unread = 0,
  bool muted = false,
  bool blocked = false,
  bool known = true,
  List<ChatAlert> alerts = const [],
}) => ChatSummary(
  chatId: _idOf(peer),
  peerName: known ? peer.nickname : null,
  peerUserId: known ? peer.id : null,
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
  final person = DemoPerson.values.firstWhere((p) => _idOf(p) == chat.chatId);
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
  final conversation = DemoConversation(
    chat.chatId,
    place: ForwardTarget.chat(chatId: chat.chatId),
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
    route: demoRoute(_wayTo(person)),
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
    _Said.content(demoImage(), ago: const Duration(hours: 18, minutes: 4)),
    const _Said('上次拍的。这次走北坡，风景更好，路也不难走。', ago: Duration(hours: 18, minutes: 3)),
    const _Said(
      '那我把登山杖也带上。',
      ago: Duration(hours: 2, minutes: 40),
      mine: true,
      path: MessagePath.relayed,
      answers: 1,
    ),
    _Said.content(demoVoice(seconds: 12), ago: const Duration(minutes: 9)),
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
      PreviewKind.image => demoImage(),
      PreviewKind.voice => demoVoice(seconds: 7),
      PreviewKind.video => demoFile('VID_0142.mp4', 'video/mp4', 18400000),
      PreviewKind.file => demoFile(text, 'application/vnd.ms-excel', 482000),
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
    final (sending, path) = switch (_wayTo(peer)) {
      null when peer == DemoPerson.shuqing => (
        const SendState.waiting(reason: WaitReason.peerChoice),
        null,
      ),
      null when !again => (const SendState.asksForServer(), null),
      null => (const SendState.sent(), MessagePath.server),
      MessagePath.server => (const SendState.sent(), MessagePath.server),
      final way => (const SendState.delivered(), way),
    };
    conversation.setSending(messageId, sending, path: path);
    _showLatest(chats, chat.chatId, conversation);
  });
}

/// Which way what the user sends to [person] goes; null for one who cannot
/// be reached now.
MessagePath? _wayTo(DemoPerson person) => switch (person) {
  DemoPerson.yuan => MessagePath.direct,
  DemoPerson.gu => MessagePath.server,
  DemoPerson.jiaming || DemoPerson.shuqing => null,
  _ => MessagePath.relayed,
};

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
