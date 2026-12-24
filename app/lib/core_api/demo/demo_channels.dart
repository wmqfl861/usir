// SPDX-License-Identifier: AGPL-3.0-only

// What is in the channels of the communities of the demo data.

import 'dart:async';

import '../generated/api/community.dart';
import '../generated/api/conversation.dart';
import '../mock/mock_community.dart';
import '../mock/mock_conversation.dart';
import 'demo_communities.dart';
import 'demo_conversations.dart';
import 'demo_people.dart';

/// Puts messages into the channels of [community]. Reading them changes what
/// its page and the list of communities count.
void fillDemoChannels(MockCommunity community) {
  final which = DemoCommunity.values.firstWhere((c) => c.id == community.id);
  final film = which == DemoCommunity.film;
  for (final channel in community.current.channels) {
    final access = channel.access;
    community.channels[channel.key] = _open(
      community,
      channel,
      access is ChannelAccess_Waiting
          ? const []
          : _said(which, channel.key).toList(),
      start: switch (access) {
        ChannelAccess_Joined(history: HistoryAccess_SinceJoined(:final reason))
            when film =>
          HistoryStart.joined(reason: reason),
        _ => const HistoryStart.beginning(),
      },
    );
    if (channel.kind == ChannelKind.announcement) {
      community.pinned = [
        for (final index in _pinned[which] ?? const <int>[])
          '${channel.roomId}-$index',
      ];
    }
  }
  for (final (person, megabytes)
      in _takes[which] ?? const <(DemoPerson, int)>[]) {
    community.setOtherFiles(demoHandle(person), megabytes * 1000 * 1000);
  }
}

/// Which announcements are pinned, by their place in [_said], the one pinned
/// last first.
const _pinned = {
  DemoCommunity.hiking: [2, 0],
  DemoCommunity.translation: [1],
};

/// How many megabytes members have sent in the chat channels.
const _takes = {
  DemoCommunity.hiking: [
    (DemoPerson.gu, 742),
    (DemoPerson.yuan, 318),
    (DemoPerson.shuqing, 96),
    (DemoPerson.me, 21),
  ],
  DemoCommunity.translation: [(DemoPerson.me, 1_990)],
};

MockConversation _open(
  MockCommunity community,
  ChannelView channel,
  List<_Said> said, {
  required HistoryStart start,
}) {
  final view = community.current;
  final messages = <MessageView>[];
  final items = <TimelineItem>[];
  for (final (index, line) in said.indexed) {
    final id = '${channel.roomId}-$index';
    final note = line.note;
    if (note != null) {
      items.add(
        TimelineItem.note(id: id, atMs: demoTime(line.ago), note: note),
      );
      continue;
    }
    final message = line.message(
      id,
      role: community.memberList
          .where((member) => member.handle == demoHandle(line.who!))
          .firstOrNull
          ?.role,
      moderates: view.role != CommunityRole.member,
      answers: switch (line.answers) {
        null => null,
        final back => messages[messages.length - back],
      },
    );
    messages.add(message);
    items.add(TimelineItem.message(message: message));
  }
  final conversation = DemoConversation(
    channel.roomId!,
    place: ForwardTarget.channel(
      communityId: view.communityId,
      key: channel.key,
    ),
    items: items,
    start: start,
    route: demoRoute(null, inChannel: true),
    state: ConversationState(
      noSend: _noSend(view, channel),
      unread: channel.unread,
      unreadMentions: messages.reversed
          .take(channel.unread)
          .where((message) => message.mentionsMe)
          .length,
      mute: view.mute ?? const MuteState(muted: false),
      mayMentionEveryone: view.role != CommunityRole.member,
      otherAccounts: const [],
    ),
    clock: () => demoTime(Duration.zero),
  );
  for (final message in messages) {
    if (message.content is MessageContent_Image) {
      conversation.thumbnailBytes[message.messageId] = demoPicture;
      conversation.mediaBytes[message.messageId] = demoPicture;
    }
  }
  conversation
    ..onSend = ((messageId) => Timer(const Duration(milliseconds: 700), () {
      // The user took it back meanwhile.
      if (conversation.message(messageId)?.sending is! SendState_Sending) {
        return;
      }
      conversation.setSending(messageId, const SendState.sent());
    }))
    ..state().listen((state) => _count(community, channel.key, state.unread));
  return conversation;
}

/// [unread] messages of the channel [key] have not been read.
void _count(MockCommunity community, String key, int unread) {
  final view = community.current;
  final channels = [
    for (final channel in view.channels)
      channel.key == key
          ? MockCommunity.copyChannel(channel, unread: unread)
          : channel,
  ];
  final all = channels.fold(0, (sum, channel) => sum + channel.unread);
  if (all == view.unread) return;
  community.current = MockCommunity.copyView(
    view,
    channels: channels,
    unread: all,
  );
}

/// Why the account cannot write in [channel].
NoSendReason? _noSend(CommunityView view, ChannelView channel) {
  if (channel.access is! ChannelAccess_Joined) {
    return const NoSendReason.notInChannel();
  }
  if (view.role != CommunityRole.member) return null;
  for (final hint in view.hints) {
    switch (hint) {
      case CommunityHint_MutedAll():
        return const NoSendReason.mutedAll();
      case CommunityHint_Muted(:final untilMs):
        return NoSendReason.muted(untilMs: untilMs);
      default:
    }
  }
  return channel.kind == ChannelKind.announcement
      ? const NoSendReason.adminsOnly()
      : null;
}

const _minute = Duration(minutes: 1);
const _hour = Duration(hours: 1);
const _day = Duration(days: 1);

/// What was said in the channel [key] of [community], the oldest first.
Iterable<_Said> _said(DemoCommunity community, String key) =>
    switch ((community, key)) {
      (DemoCommunity.hiking, 'announcements') => [
        _Said(
          DemoPerson.jiaming,
          '这周六走北线，早上七点在南门集合，下午四点左右下山。要去的人周四之前在“综合聊天”里说一声。',
          _day * 3 + _hour * 4,
        ),
        _Said(DemoPerson.me, '群公告只发活动和安全方面的事，讨论请到“综合聊天”。', _day * 2),
        _Said(
          DemoPerson.ada,
          'Rain is likely after noon on Saturday. Please bring a rain jacket '
          'and a dry pair of socks.',
          _hour * 5,
        ),
      ],
      (DemoCommunity.hiking, 'general') => [
        _Said(DemoPerson.gu, '上周的照片我放到群文件里了。', _day + _hour * 3),
        _Said(
          DemoPerson.mika,
          'The view from the ridge was amazing!',
          _day + _hour * 2,
        ),
        _Said(DemoPerson.me, '谢谢老顾！', _day + _hour, answers: 2),
        _Said.note(
          TimelineNote.member(
            name: DemoPerson.hemiao.nickname,
            others: 0,
            change: MemberChange.joined,
            byOperator: false,
          ),
          _hour * 3,
        ),
        _Said(DemoPerson.shuqing, '周六的路线定了吗？北线要走多久？', _minute * 48),
        _Said(
          DemoPerson.jiaming,
          '定了，六个小时左右，中间有两处可以补水的地方。',
          _minute * 45,
          answers: 1,
        ),
        _Said(DemoPerson.gu, '我的车还能坐两个人，要搭车的到“拼车”里说。', _minute * 40),
        _Said.content(
          DemoPerson.yuan,
          MessageContent.text(
            text: '@${DemoPerson.me.nickname} 集合的地方还是南门吗？',
            mentions: [
              Mention(
                start: 0,
                end: DemoPerson.me.nickname!.length + 1,
                target: const MentionTarget.me(),
              ),
            ],
          ),
          _minute * 12,
          mentionsMe: true,
        ),
        _Said(DemoPerson.nameless, '我第一次来，一定要穿登山鞋吗？', _minute * 3),
      ],
      (DemoCommunity.hiking, 'routes') => [
        _Said(
          DemoPerson.ada,
          'Has anyone walked the loop past the old quarry?',
          _day * 6,
        ),
        _Said(
          DemoPerson.jiaming,
          '走过，中间有一段碎石坡，下雨天不要走。',
          _day * 6 - _hour,
          answers: 1,
        ),
        _Said.content(DemoPerson.gu, demoImage(), _day * 5),
        _Said(DemoPerson.gu, '坡顶往北看是这样的。', _day * 5 - _minute),
      ],
      (DemoCommunity.hiking, 'rides') => [
        _Said(DemoPerson.gu, '周六有两个空位，六点二十从城东出发。', _day * 3),
        _Said(DemoPerson.shuqing, '我要一个，谢谢！', _day * 2 + _hour * 3),
        _Said(DemoPerson.hemiao, '还有位置吗？', _minute * 30),
      ],
      (DemoCommunity.hiking, 'files') => [
        _Said.content(
          DemoPerson.jiaming,
          demoFile('北线路线图.pdf', 'application/pdf', 2_400_000, here: true),
          _day * 9,
        ),
        _Said.content(
          DemoPerson.me,
          demoFile('装备清单.xlsx', 'application/vnd.ms-excel', 48_000, here: true),
          _day * 8,
        ),
        _Said.content(DemoPerson.ada, demoImage(), _day * 5),
        _Said.content(
          DemoPerson.yuan,
          demoFile(
            '周末爬山 2026 年下半年的路线、集合地点和备用的下山路线（讨论稿）.docx',
            'application/msword',
            640_000,
          ),
          _day * 2 + _hour * 5,
        ),
        _Said.content(
          DemoPerson.gu,
          demoFile('上周的照片.zip', 'application/zip', 86_000_000),
          _day + _hour * 3,
        ),
      ],
      (DemoCommunity.translation, 'announcements') => [
        _Said(
          DemoPerson.ada,
          'Version 2.4 is ready for translation. 2.4 版的文字可以开始翻译了。',
          _day * 4,
        ),
        _Said(DemoPerson.me, '术语表更新了，翻译之前先看一眼“术语讨论”。', _day * 2),
      ],
      (DemoCommunity.translation, 'general') => _busy(
        const [DemoPerson.noor, DemoPerson.tomas, DemoPerson.qiao],
        150,
        _minute * 9,
      ),
      (DemoCommunity.translation, 'terms') => [
        _Said(
          DemoPerson.noor,
          'Should “thread” stay in English?',
          _day * 2 + _hour,
        ),
        _Said(DemoPerson.me, '不用，界面里都叫“话题”。', _day * 2, answers: 1),
      ],
      (DemoCommunity.translation, 'files') => [
        _Said.content(
          DemoPerson.ada,
          demoFile('glossary-2.4.csv', 'text/csv', 96_000),
          _day * 4,
        ),
      ],
      (DemoCommunity.games, 'announcements') => [
        _Said(DemoPerson.mika, '这几天全员禁言，周末的活动照常。', _hour * 20),
      ],
      (DemoCommunity.games, 'general') => [
        _Said(DemoPerson.tomas, 'Are we still on for Saturday?', _day * 2),
        _Said(DemoPerson.me, '在，我带两副新的。', _day * 2 - _hour, answers: 1),
        _Said(DemoPerson.noor, '好，周六见。', _day * 2 - _hour * 2),
      ],
      (DemoCommunity.film, 'announcements') => [
        _Said(DemoPerson.yelan, '这个月的主题是“雨”，月底之前发到群文件里。', _day * 11),
      ],
      (DemoCommunity.film, 'general') => _busy(
        const [DemoPerson.yelan, DemoPerson.gu],
        32,
        _hour * 4,
      ),
      (DemoCommunity.film, 'files') => [
        _Said.content(
          DemoPerson.gu,
          demoFile('冲洗时间表.pdf', 'application/pdf', 310_000),
          _day * 40,
        ),
      ],
      // What stayed on the phone of a community that the account left.
      (_, 'general') when community.index > DemoCommunity.film.index => [
        _Said(DemoPerson.zhiyuan, '明天老地方见？', _day * 70),
        _Said(DemoPerson.me, '好，八点到。', _day * 70 - _hour, answers: 1),
      ],
      _ => const [],
    };

/// A channel in which [people] said something [count] times, one [every] so
/// often, up to now.
Iterable<_Said> _busy(List<DemoPerson> people, int count, Duration every) => [
  for (var number = 0; number < count; number++)
    _Said(
      people[number * number % 7 % people.length],
      _chatter[number * 3 % _chatter.length],
      every * (count - number),
    ),
];

const _chatter = [
  '好的，我今天晚上看。',
  'I can take the next chapter.',
  '这一句是不是太长了？拆成两句更好读。',
  '同意。',
  'Thanks, that is much clearer now.',
  '有没有人试过新的版本？',
  '我改了三处，麻烦再看一遍。',
  'Looks good to me.',
  '周末之前应该能做完。',
  '这个词前面用的是另一种说法，我统一一下。',
  'See you all next week!',
];

/// Something that was said or that happened in a channel, [ago] before now.
class _Said {
  const _Said(DemoPerson this.who, String this._text, this.ago, {this.answers})
    : _content = null,
      mentionsMe = false,
      note = null;

  const _Said.content(
    DemoPerson this.who,
    MessageContent this._content,
    this.ago, {
    this.mentionsMe = false,
  }) : _text = null,
       answers = null,
       note = null;

  const _Said.note(TimelineNote this.note, this.ago)
    : who = null,
      _text = null,
      _content = null,
      answers = null,
      mentionsMe = false;

  /// Who said it.
  final DemoPerson? who;
  final String? _text;
  final MessageContent? _content;

  /// What happened.
  final TimelineNote? note;

  /// How long ago.
  final Duration ago;

  /// How many messages before it is the one that it answers.
  final int? answers;

  /// Whether it mentions the account.
  final bool mentionsMe;

  /// The message, from somebody who has the [role] now. The account may
  /// delete those of others when it [moderates] the community.
  MessageView message(
    String id, {
    required CommunityRole? role,
    required bool moderates,
    MessageView? answers,
  }) {
    final mine = who == DemoPerson.me;
    const sent = SendState.sent();
    return MessageView(
      messageId: id,
      sender: MessageSender(
        memberId: demoHandle(who!),
        name: who!.nickname,
        role: role,
      ),
      outgoing: mine,
      sentAtMs: demoTime(ago),
      content:
          _content ?? MessageContent.text(text: _text!, mentions: const []),
      quote: answers == null
          ? null
          : Quote(messageId: answers.messageId, quoted: mockQuoted(answers)),
      mentionsMe: mentionsMe,
      sending: mine ? sent : null,
      actions: mine
          ? mockActions(sent)
          : [
              MessageAction.quote,
              MessageAction.forward,
              if (moderates) MessageAction.delete,
              MessageAction.report,
            ],
    );
  }
}
