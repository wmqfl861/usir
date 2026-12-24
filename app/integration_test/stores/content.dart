// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:flutter/services.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/demo/demo_conversations.dart';
import 'package:usir_app/core_api/demo/demo_directory.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

/// The moment that the pictures show: on the eve of the walk that everybody
/// talks about, at the time that the phone shows at the top.
final storeTime = DateTime(2026, 6, 12, 9, 41);

/// Whom the pictures show.
enum _Person { me, friend, admin, asker, driver, rider, reader }

/// What the pictures show in one language: a community that goes walking, and
/// friends of the user. Everybody and everything in it is invented.
class StoreContent {
  const StoreContent._({
    required this.language,
    required this._names,
    required this.communityName,
    required this._description,
    required this._channels,
    required this._inChannel,
    required this._inChat,
    required this._listed,
  });

  /// In each language that the app speaks.
  static const all = [_chinese, _english];

  final String language;
  final Map<_Person, String> _names;

  final String communityName;
  final String _description;

  /// The names of its channels: the announcements, the one that a picture
  /// shows, two more, and the files.
  final List<String> _channels;

  /// What is said there, and in the chat with [_Person.friend].
  final List<_Said> _inChannel;
  final List<_Said> _inChat;

  /// The communities in the public directory.
  final List<_Listed> _listed;

  /// The community, its channel and the chat that pictures show.
  static const communityId = 'store-community';
  static const channelKey = 'general';
  static const chatId = 'store-chat';

  static const _server = UsirConstants.officialServerName;

  /// The app before anybody has logged in.
  MockUsirApp signedOut() => MockUsirApp(phone: MockPhone(servers: _servers));

  /// The app of [_Person.me]. The pictures in the messages show [photo], a
  /// PNG file.
  MockUsirApp signedIn(Uint8List photo) => MockUsirApp(
    phone: MockPhone(
      session: SessionState(
        phase: SessionPhase.signedIn,
        userId: _id(_Person.me),
      ),
      servers: _servers,
    ),
    chats: _chats(photo),
    communities: MockCommunitiesApi(
      userId: _id(_Person.me),
      serverName: _server,
      communities: [_community(photo)],
      clock: _now,
    ),
    directory: MockDirectoryApi(
      categoryList: demoCategories,
      cards: [for (final card in _listed) card.card(language)],
    ),
  );

  static List<MockServer> get _servers => [MockServer(name: _server)];

  static String _id(_Person person) =>
      '@u${person.name.padRight(16, 'a')}:$_server';

  MockCommunity _community(Uint8List photo) {
    const kinds = [
      ChannelKind.announcement,
      ChannelKind.chat,
      ChannelKind.chat,
      ChannelKind.chat,
      ChannelKind.files,
    ];
    const keys = ['announcements', channelKey, 'routes', 'rides', 'files'];
    final community = MockCommunity(
      CommunityView(
        communityId: communityId,
        serverName: _server,
        name: communityName,
        description: _description,
        state: const CommunityState.member(),
        role: CommunityRole.member,
        joinMode: JoinMode.approval,
        settings: MockCommunity.defaultSettings,
        channels: [
          for (final (index, name) in _channels.indexed)
            ChannelView(
              key: keys[index],
              name: name,
              kind: kinds[index],
              order: index,
              roomId: 'store-room-$index',
              access: const ChannelAccess.joined(history: HistoryAccess.full()),
              unread: 0,
            ),
        ],
        unread: 0,
        actions: MockCommunity.actionsFor(
          CommunityRole.member,
          JoinMode.approval,
        ),
        applications: 0,
        hints: const [],
      ),
      userId: _id(_Person.me),
      members: [
        for (final MapEntry(key: person, value: name) in _names.entries)
          MemberEntry(
            handle: person.name,
            userId: _id(person),
            isMe: person == _Person.me,
            invited: false,
            displayName: name,
            role: _roleOf(person),
            actions: const [],
          ),
      ],
      clock: _now,
    );
    for (final (index, key) in keys.indexed) {
      community.channels[key] = _conversation(
        'store-room-$index',
        key == channelKey ? _inChannel : const [],
        photo,
        inChannel: true,
      );
    }
    return community;
  }

  static CommunityRole _roleOf(_Person person) =>
      person == _Person.admin ? CommunityRole.owner : CommunityRole.member;

  MockChatsApi _chats(Uint8List photo) {
    final last = _inChat.last;
    final chats = MockChatsApi(
      userId: _id(_Person.me),
      chats: [
        ChatSummary(
          chatId: chatId,
          peerName: _names[_Person.friend],
          peerUserId: _id(_Person.friend),
          state: ChatState.active,
          lastMessage: ChatPreview(
            kind: PreviewKind.text,
            text: last.text,
            outgoing: last.who == _Person.me,
            sentAtMs: _before(last.ago),
            path: last.path,
          ),
          unreadCount: 0,
          muted: false,
          blocked: false,
          alerts: const [],
        ),
      ],
      clock: _now,
    );
    chats.conversations[chatId] = _conversation(
      chatId,
      _inChat,
      photo,
      inChannel: false,
    );
    return chats;
  }

  MockConversation _conversation(
    String id,
    List<_Said> said,
    Uint8List photo, {
    required bool inChannel,
  }) {
    final messages = <MessageView>[];
    for (final (index, line) in said.indexed) {
      messages.add(
        line.message(
          '$id-$index',
          sender: !inChannel
              ? null
              : MessageSender(
                  memberId: line.who.name,
                  name: _names[line.who],
                  role: _roleOf(line.who),
                ),
          mentioned: _names[_Person.me]!,
          answers: switch (line.answers) {
            null => null,
            final back => messages[index - back],
          },
        ),
      );
    }
    final conversation = MockConversation(
      id,
      items: [
        if (!inChannel)
          TimelineItem.note(
            id: '$id-start',
            atMs: messages.first.sentAtMs - 60000,
            note: const TimelineNote.chatStarted(),
          ),
        for (final message in messages) TimelineItem.message(message: message),
      ],
      clock: _now,
    );
    for (final message in messages) {
      if (message.content is MessageContent_Image) {
        conversation.thumbnailBytes[message.messageId] = photo;
        conversation.mediaBytes[message.messageId] = photo;
      }
    }
    return conversation;
  }
}

/// Something that somebody says.
class _Said {
  const _Said(this.who, String this.text, this.ago, {this.path, this.answers})
    : seconds = null;

  const _Said.photo(this.who, this.ago, {this.path})
    : text = null,
      seconds = null,
      answers = null;

  const _Said.voice(this.who, int this.seconds, this.ago, {this.path})
    : text = null,
      answers = null;

  final _Person who;

  /// The text of one that is a text, and the length of a voice message.
  final String? text;
  final int? seconds;

  /// How long ago.
  final Duration ago;

  /// How it travelled in a private chat.
  final MessagePath? path;

  /// How many messages before it is the one that it answers.
  final int? answers;

  /// [sender] stands above those in a channel. A text that begins with an @
  /// and [mentioned] mentions the user.
  MessageView message(
    String id, {
    required MessageSender? sender,
    required String mentioned,
    required MessageView? answers,
  }) {
    final mentionsMe = text?.startsWith('@$mentioned') ?? false;
    return MessageView(
      messageId: id,
      sender: sender,
      outgoing: who == _Person.me,
      sentAtMs: _before(ago),
      content: switch ((text, seconds)) {
        (final text?, _) => MessageContent.text(
          text: text,
          mentions: [
            if (mentionsMe)
              Mention(
                start: 0,
                end: mentioned.length + 1,
                target: const MentionTarget.me(),
              ),
          ],
        ),
        (_, final seconds?) => demoVoice(seconds: seconds),
        _ => MessageContent.image(
          file: AttachmentInfo(
            name: 'IMG_0141.png',
            size: BigInt.from(1800000),
            mediaType: 'image/png',
            state: const AttachmentState.local(),
          ),
          width: photoSize.width.toInt(),
          height: photoSize.height.toInt(),
        ),
      },
      quote: answers == null
          ? null
          : Quote(messageId: answers.messageId, quoted: mockQuoted(answers)),
      mentionsMe: mentionsMe,
      sending: who != _Person.me
          ? null
          : sender == null
          ? const SendState.delivered()
          : const SendState.sent(),
      path: path,
      actions: const [],
    );
  }
}

/// The size of the picture in the messages.
const photoSize = Size(1200, 800);

/// A community in the public directory.
class _Listed {
  const _Listed(
    this.category,
    this.name,
    this.description,
    this.tags,
    this.members, {
    this.encrypted = false,
  });

  final String category;
  final String name;
  final String description;
  final List<String> tags;
  final int members;

  /// Whoever wants to join applies, and what is said there is encrypted.
  final bool encrypted;

  DirectoryCard card(String language) => DirectoryCard(
    communityId: 'store-listed-$name',
    serverName: StoreContent._server,
    name: name,
    description: description,
    category: category,
    tags: tags,
    lang: language == 'zh' ? 'zh-Hans' : language,
    joinMode: encrypted ? JoinMode.approval : JoinMode.open,
    memberCount: members,
    updatedAtMs: _before(const Duration(days: 3)),
  );
}

int _now() => clock.now().millisecondsSinceEpoch;
int _before(Duration ago) => clock.now().subtract(ago).millisecondsSinceEpoch;

const _direct = MessagePath.direct;
const _server = MessagePath.server;

const _chinese = StoreContent._(
  language: 'zh',
  names: {
    _Person.me: '林小满',
    _Person.friend: '周予安',
    _Person.admin: '陈家明',
    _Person.asker: '沈书晴',
    _Person.driver: '老顾',
    _Person.rider: '何苗',
    _Person.reader: '许知远',
  },
  communityName: '周末爬山',
  description: '每个周末走一条线，新手友好。集合时间和装备要求看群公告。',
  channels: ['群公告', '综合聊天', '路线讨论', '拼车', '群文件'],
  inChannel: [
    _Said(_Person.asker, '明天的路线定了吗？北线要走多久？', Duration(minutes: 49)),
    _Said(
      _Person.admin,
      '定了，六个小时左右，中间有两处可以补水的地方。',
      Duration(minutes: 46),
      answers: 1,
    ),
    _Said.photo(_Person.driver, Duration(minutes: 31)),
    _Said(_Person.driver, '上周在山脊上拍的。', Duration(minutes: 31)),
    _Said(_Person.friend, '@林小满 集合的地方还是南门吗？', Duration(minutes: 17)),
    _Said(_Person.me, '对，南门，早上七点。记得带雨衣。', Duration(minutes: 15)),
    _Said(_Person.rider, '我的车还有两个空位，要搭车的到“拼车”里说一声。', Duration(minutes: 8)),
  ],
  inChat: [
    _Said(
      _Person.me,
      '上周的照片收到了，拍得真好。',
      Duration(hours: 14, minutes: 24),
      path: _server,
    ),
    _Said(
      _Person.friend,
      '周六想再去一次北坡，你有空吗？',
      Duration(hours: 14, minutes: 20),
      path: _server,
    ),
    _Said(
      _Person.me,
      '有空，走哪条线？',
      Duration(hours: 14, minutes: 12),
      path: _server,
    ),
    _Said.photo(_Person.friend, Duration(hours: 14, minutes: 5), path: _direct),
    _Said(
      _Person.friend,
      '走山脊，风景更好，路也不难走。',
      Duration(hours: 14, minutes: 4),
      path: _direct,
    ),
    _Said.voice(_Person.friend, 12, Duration(minutes: 26), path: _direct),
    _Said(
      _Person.me,
      '那我把登山杖也带上。',
      Duration(minutes: 22),
      path: _direct,
      answers: 2,
    ),
    _Said(_Person.friend, '好，老顾也去，他开车。', Duration(minutes: 9), path: _direct),
    _Said(_Person.me, '那就早上七点，南门见！', Duration(minutes: 6), path: _direct),
  ],
  listed: [
    _Listed('outdoors', '城市骑行', '晚上七点半出发，二十公里，不拉爆。', ['骑行', '夜骑'], 1240),
    _Listed(
      'outdoors',
      '观鸟记录',
      '交换观察点和照片，保护鸟类的位置。',
      ['观鸟'],
      386,
      encrypted: true,
    ),
    _Listed('technology', '家庭服务器', '自己搭服务器的人，聊硬件、网络和备份。', ['自建', '硬件'], 912),
    _Listed('reading', '科幻读者', '新书、旧书和改编。每月一起读一本。', ['科幻'], 655),
    _Listed('games', '桌游开团', '找人、约时间、报名。', ['桌游'], 274, encrypted: true),
    _Listed('local', '城南邻里', '借工具、拼菜、找走失的猫。', ['邻里'], 163, encrypted: true),
    _Listed('music', '吉他新手村', '从和弦开始，每周一首歌。', ['吉他', '新手友好'], 508),
    _Listed('technology', '地图编辑', '一起画开放的地图。', ['地图', '开放数据'], 231),
  ],
);

const _english = StoreContent._(
  language: 'en',
  names: {
    _Person.me: 'Emma',
    _Person.friend: 'Lucy',
    _Person.admin: 'Ben',
    _Person.asker: 'Grace',
    _Person.driver: 'Omar',
    _Person.rider: 'Priya',
    _Person.reader: 'Noah',
  },
  communityName: 'Weekend Hikers',
  description:
      'One route every weekend, and beginners are welcome. Announcements say '
      'where we meet and what to bring.',
  channels: ['Announcements', 'General', 'Routes', 'Rides', 'Files'],
  inChannel: [
    _Said(
      _Person.asker,
      'Is the route for tomorrow settled? How long does the north ridge take?',
      Duration(minutes: 49),
    ),
    _Said(
      _Person.admin,
      'It is. About six hours, with two places to fill your bottles.',
      Duration(minutes: 46),
      answers: 1,
    ),
    _Said.photo(_Person.driver, Duration(minutes: 31)),
    _Said(_Person.driver, 'Last week on the ridge.', Duration(minutes: 31)),
    _Said(
      _Person.friend,
      '@Emma Do we still meet at the south gate?',
      Duration(minutes: 17),
    ),
    _Said(
      _Person.me,
      'Yes, the south gate at seven. Please bring a raincoat.',
      Duration(minutes: 15),
    ),
    _Said(
      _Person.rider,
      'I have two free seats. Write in “Rides” if you want one.',
      Duration(minutes: 8),
    ),
  ],
  inChat: [
    _Said(
      _Person.me,
      'The pictures from last week are lovely, thank you.',
      Duration(hours: 14, minutes: 24),
      path: _server,
    ),
    _Said(
      _Person.friend,
      'I feel like the north side again on Saturday. Are you free?',
      Duration(hours: 14, minutes: 20),
      path: _server,
    ),
    _Said(
      _Person.me,
      'I am. Which way do we go up?',
      Duration(hours: 14, minutes: 12),
      path: _server,
    ),
    _Said.photo(_Person.friend, Duration(hours: 14, minutes: 5), path: _direct),
    _Said(
      _Person.friend,
      'Along the ridge. The view is better, and it is not steep.',
      Duration(hours: 14, minutes: 4),
      path: _direct,
    ),
    _Said.voice(_Person.friend, 12, Duration(minutes: 26), path: _direct),
    _Said(
      _Person.me,
      'Then I will bring my poles.',
      Duration(minutes: 22),
      path: _direct,
      answers: 2,
    ),
    _Said(
      _Person.friend,
      'Good. Omar comes too, and he drives.',
      Duration(minutes: 9),
      path: _direct,
    ),
    _Said(
      _Person.me,
      'Seven at the south gate, then!',
      Duration(minutes: 6),
      path: _direct,
    ),
  ],
  listed: [
    _Listed(
      'outdoors',
      'City Cycling',
      'Twenty kilometres every evening at half past seven. Nobody is left behind.',
      ['cycling', 'evenings'],
      1240,
    ),
    _Listed(
      'outdoors',
      'Bird Notes',
      'Places and pictures. We keep nests a secret.',
      ['birds'],
      386,
      encrypted: true,
    ),
    _Listed(
      'technology',
      'Home Servers',
      'For people who run their own: hardware, networks and backups.',
      ['self-hosting', 'hardware'],
      912,
    ),
    _Listed(
      'reading',
      'Science Fiction Readers',
      'Old books, new books and films. We read one together every month.',
      ['science fiction'],
      655,
    ),
    _Listed(
      'games',
      'Board Game Nights',
      'Find players, pick an evening, sign up.',
      ['board games'],
      274,
      encrypted: true,
    ),
    _Listed(
      'local',
      'South Side Neighbours',
      'Borrow tools, share vegetables, look for lost cats.',
      ['neighbours'],
      163,
      encrypted: true,
    ),
    _Listed(
      'music',
      'Guitar from Scratch',
      'We begin with chords, and learn a song a week.',
      ['guitar', 'beginners'],
      508,
    ),
    _Listed('technology', 'Map Makers', 'Drawing the open map together.', [
      'maps',
      'open data',
    ], 231),
  ],
);
