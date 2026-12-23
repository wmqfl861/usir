// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';

import '../generated/api/chats.dart';
import '../mock/mock_chats.dart';
import 'demo_communities.dart';
import 'demo_people.dart';

/// The private chats of the demo data: every state, every kind of latest
/// message on every way it can travel, and every alert.
MockChatsApi demoChatsApi() => MockChatsApi(
  userId: DemoPerson.me.id,
  chats: demoChats(),
  peers: {'demo-chat-hemiao': DemoPerson.hemiao.id},
  names: {for (final person in DemoPerson.values) person.id: ?person.nickname},
  members: {
    for (final person in DemoPerson.values)
      (DemoCommunity.hiking.id, demoHandle(person)): MockMember(
        userId: person.id,
        name: person.nickname,
      ),
  },
  requestsLeft: 20,
  clock: () => clock.now().millisecondsSinceEpoch,
);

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
