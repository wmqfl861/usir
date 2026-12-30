// SPDX-License-Identifier: AGPL-3.0-only

// Sending a message on to another private chat or a channel: where the user
// can choose to, what they see before it goes, and files that have to come to
// this phone first.
@TestOn('linux')
library;

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/conversation/anchored_list.dart';
import 'package:usir_app/features/conversation/image_page.dart';
import 'package:usir_app/features/messages/contact_page.dart';
import 'package:usir_app/features/messages/forward_page.dart';
import 'package:usir_app/features/messages/forward_to_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';

import '../communities/communities.dart' as rooms;
import '../conversation/conversations.dart' as talk;
import '../conversation/conversations.dart' show bubble, item, loadImages;
import 'pages.dart';

/// The chats and communities of the user. In the chat [here] are the messages
/// that they forward.
class _Places {
  _Places({
    List<MessageView>? messages,
    List<ChatSummary>? chats,
    List<CommunityView> communities = const [],
  }) : here = MockConversation(
         'chat',
         items: [
           for (final message
               in messages ?? [talk.incoming('text', '周六早上七点，南门集合。')])
             item(message),
         ],
       ),
       chats = MockChatsApi(
         userId: rooms.me,
         chats: [
           chatWith(),
           ...chats ?? [chatWith(id: 'ben', name: '小本', user: ben)],
         ],
       ),
       communities = rooms.TestCommunities(views: communities) {
    this.chats.conversations['chat'] = here;
  }

  final MockConversation here;
  final MockChatsApi chats;
  final rooms.TestCommunities communities;

  late final core = rooms.signedIn(communities, chats: chats);

  /// The chat with [ben], which files go to by [route].
  MockConversation toBen({FileRoute route = const FileRoute()}) =>
      chats.conversations['ben'] = MockConversation('ben', route: route);
}

/// A file, a voice message or a picture that is [state].
AttachmentInfo _file(
  AttachmentState state, {
  String? name = '山顶.mp4',
  int? size = 85_000_000,
}) => AttachmentInfo(
  name: name,
  size: size == null ? null : BigInt.from(size),
  state: state,
);

/// A video that Ada sent, which is not on this phone unless a [state] says
/// so.
MessageView _video({
  int? size = 85_000_000,
  AttachmentState state = const AttachmentState.remote(),
}) => talk.incoming(
  'file',
  '',
  content: MessageContent.file(file: _file(state, size: size)),
);

MessageView _picture({
  String? name,
  AttachmentState state = const AttachmentState.local(),
}) => talk.incoming(
  'file',
  '',
  content: MessageContent.image(
    file: _file(state, name: name, size: 480_000),
    width: 480,
    height: 360,
  ),
);

final _voice = talk.incoming(
  'file',
  '',
  content: MessageContent.voice(
    file: _file(const AttachmentState.local(), name: null, size: 96_000),
    durationMs: 12_400,
    waveform: Uint8List.fromList([for (var i = 0; i < 40; i++) i * 37 % 100]),
  ),
);

/// Straight to the phone of the peer, and through the server with files of at
/// most [bytes].
const _direct = FileRoute(path: MessagePath.direct);
FileRoute _atMost(int bytes) =>
    FileRoute(path: MessagePath.server, maxBytes: BigInt.from(bytes));

/// A community with a channel of every kind.
CommunityView _community({
  CommunityRole role = CommunityRole.member,
  JoinMode joinMode = JoinMode.approval,
}) => rooms.communityIn(
  const CommunityState.member(),
  role: role,
  joinMode: joinMode,
  channels: [
    rooms.channelIn('news', '群公告', kind: ChannelKind.announcement),
    rooms.channelIn('general', '综合聊天'),
    rooms.channelIn('files', '群文件', kind: ChannelKind.files),
  ],
);

void main() {
  talk.setUpGoldens();

  final send = key('forward.send');
  final stop = key('forward.stop');
  final field = key('forward.find');
  final toBen = key('forward.chat.ben');
  final toHiking = key('forward.community.${rooms.hiking}');
  Finder channel(String id) => key('forward.channel.$id');

  /// Opens the menu of the message [id] and there the page where the user
  /// chooses where it goes.
  Future<void> forward(WidgetTester tester, String id) async {
    // A long one with large text is higher than the screen.
    final seen = tester
        .getRect(bubble(id))
        .intersect(tester.getRect(find.byType(AnchoredList)));
    await tester.longPressAt(seen.center);
    await talk.settle(tester);
    await tapOn(tester, find.byIcon(Icons.shortcut));
  }

  /// Chooses [place] in the list, wherever it is there.
  Future<void> choose(WidgetTester tester, Finder place) async {
    if (place.evaluate().isEmpty) {
      await tester.dragUntilVisible(
        place,
        find.byType(CustomScrollView),
        const Offset(0, -100),
      );
    }
    await tapOn(tester, place);
  }

  /// Does that in the chat that has the message.
  Future<void> begin(
    WidgetTester tester,
    _Places now, {
    String id = 'text',
  }) async {
    await pumpPage(tester, now.core, const PrivateChatPage(chatId: 'chat'));
    await forward(tester, id);
  }

  /// Nothing but the chat that the message is in is open any more.
  void expectBack() {
    expect(find.byType(ForwardPage, skipOffstage: false), findsNothing);
    expect(find.byType(ForwardToPage, skipOffstage: false), findsNothing);
    expect(find.byType(PrivateChatPage), findsOne);
  }

  const toBenTarget = ForwardTarget.chat(chatId: 'ben');

  // What it looks like.

  final demoChat = demoChats().first.chatId;

  talk.pageGolden(
    'forward',
    core: demoCore,
    page: () => PrivateChatPage(chatId: demoChat),
    act: (tester) => forward(tester, '$demoChat-8'),
  );

  talk.pageGolden(
    'forward_channels',
    core: demoCore,
    page: () => PrivateChatPage(chatId: demoChat),
    act: (tester) async {
      await forward(tester, '$demoChat-8');
      await choose(tester, key('forward.community.${DemoCommunity.hiking.id}'));
    },
  );

  for (final (name, places, target) in [
    (
      'forward_text',
      () => _Places(
        messages: [
          talk.incoming(
            'file',
            '周六走云台环线，早上七点南门集合，带两升水和雨衣。\n\n'
                '全程十四公里，爬升九百米，下午四点前下山。第一次来的朋友走在中间，'
                '前后都有人。路上有两处要过溪，鞋子最好防水。下雨就改到下周，'
                '周五晚上八点在这里说。车位还有三个，要拼车的回一声。'
                '午饭自己带，山上没有店，也没有信号。',
          ),
        ],
        communities: [_community(joinMode: JoinMode.open)],
      ),
      toHiking,
    ),
    (
      'forward_file',
      () => _Places(messages: [_video()])..toBen(route: _direct),
      toBen,
    ),
    ('forward_voice', () => _Places(messages: [_voice]), toBen),
    (
      'forward_alert',
      () => _Places(
        messages: [talk.incoming('file', '周六早上七点，南门集合。')],
        chats: [
          chatWith(
            id: 'ben',
            name: '小本',
            user: ben,
            alerts: [ChatAlert.identityChanged],
          ),
        ],
      ),
      toBen,
    ),
  ]) {
    talk.pageGolden(
      name,
      core: () => places().core,
      page: () => const PrivateChatPage(chatId: 'chat'),
      act: (tester) async {
        await forward(tester, 'file');
        await choose(tester, target);
      },
    );
  }

  late _Places shown;

  talk.pageGolden(
    'forward_picture',
    core: () {
      shown = _Places(messages: [_picture()])..toBen(route: _atMost(100 << 20));
      shown.here.thumbnailBytes['file'] = talk.demoPicture;
      return shown.core;
    },
    page: () => const PrivateChatPage(chatId: 'chat'),
    act: (tester) async {
      await forward(tester, 'file');
      await choose(tester, toBen);
      await loadImages(tester);
    },
  );

  talk.pageGolden(
    'forward_download',
    core: () {
      shown = _Places(messages: [_video()])..toBen(route: _direct);
      return shown.core;
    },
    page: () => const PrivateChatPage(chatId: 'chat'),
    act: (tester) async {
      await forward(tester, 'file');
      await choose(tester, toBen);
      await tapOn(tester, send);
      shown.here.reportTransfer(
        'file',
        TaskProgress(
          done: BigInt.from(31_000_000),
          total: BigInt.from(85_000_000),
          stage: 'download',
        ),
      );
    },
  );

  talk.pageGolden(
    'forward_nowhere',
    // The only chat ends while the user looks for a place.
    core: () => (shown = _Places(chats: const [])).core,
    page: () => const PrivateChatPage(chatId: 'chat'),
    act: (tester) async {
      await forward(tester, 'text');
      shown.chats.peerLeaves('chat');
    },
  );

  // Where to.

  testWidgets('Offers the private chats in which the user can write', (
    tester,
  ) async {
    await begin(
      tester,
      _Places(
        chats: [
          chatWith(id: 'ben', name: null, user: ben),
          chatWith(
            id: 'warned',
            name: 'Cleo',
            alerts: [ChatAlert.peerUnconfirmed],
          ),
          chatWith(id: 'asked', state: ChatState.requested),
          chatWith(id: 'asks', state: ChatState.incoming, user: null),
          chatWith(id: 'refused', state: ChatState.declined),
          chatWith(id: 'left', state: ChatState.peerLeft),
          chatWith(id: 'blocked', user: '@ueve:usir.test', blocked: true),
        ],
      ),
    );
    expect(keyStarting('forward.chat.'), findsNWidgets(3));
    Finder within(String id, String text) =>
        find.descendant(of: key('forward.chat.$id'), matching: find.text(text));
    // Names can be alike, so each says which account it is, once.
    expect(within('chat', 'Ada'), findsOne);
    expect(within('chat', ada), findsOne);
    expect(within('ben', ben), findsOne);
    expect(within('warned', '对方没有经过本机确认，不能发送'), findsOne);
    expect(find.text('社群'), findsNothing);
  });

  testWidgets('Has a few private chats at first, and all of them on demand', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 1200);
    addTearDown(tester.view.reset);
    List<ChatSummary> others(int count) => [
      for (var number = 1; number <= count; number++)
        chatWith(
          id: '$number',
          name: 'Friend $number',
          user: '@u$number:x.test',
        ),
    ];
    final chats = keyStarting('forward.chat.');

    await begin(tester, _Places(chats: others(5)));
    expect(chats, findsNWidgets(6));
    expect(key('forward.all'), findsNothing);

    await begin(tester, _Places(chats: others(6), communities: [_community()]));
    expect(chats, findsNWidgets(5));
    expect(toHiking, findsOne);
    await tapOn(tester, find.text('全部 7 个私聊'));
    expect(chats, findsNWidgets(7));
    expect(key('forward.all'), findsNothing);
  });

  testWidgets('Finds chats by name and account, and communities by name', (
    tester,
  ) async {
    await begin(
      tester,
      _Places(
        chats: [
          for (var number = 1; number <= 9; number++)
            chatWith(
              id: '$number',
              name: '同事 $number',
              user: '@u$number:x.test',
            ),
          chatWith(id: 'ben', name: 'Ben Hiker', user: ben),
        ],
        communities: [
          _community(),
          rooms.communityIn(
            const CommunityState.member(),
            id: 'films',
            name: 'Hikers on film',
          ),
        ],
      ),
    );
    // Also one that is not among the first.
    expect(toBen, findsNothing);
    await typeInto(tester, field, ' hiker ');
    expect(toBen, findsOne);
    expect(keyStarting('forward.chat.'), findsOne);
    expect(key('forward.community.films'), findsOne);
    expect(toHiking, findsNothing);

    await typeInto(tester, field, 'other.test');
    expect(toBen, findsOne);
    expect(keyStarting('forward.community.'), findsNothing);

    await typeInto(tester, field, 'nobody');
    expect(find.text('没有找到这样的私聊或社群'), findsOne);
    await choose(tester, key('forward.clear'));
    expect(keyStarting('forward.chat.'), findsNWidgets(5));
  });

  testWidgets('Has room beside the keyboard of a phone on its side', (
    tester,
  ) async {
    await begin(
      tester,
      _Places(
        chats: [chatWith(id: 'ben', name: 'Ben Hiker', user: ben)],
        communities: [_community()],
      ),
    );
    await rooms.layOnItsSide(tester);
    await typeInto(tester, field, 'ben');
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -90));
    await talk.settle(tester);
    await tapOn(tester, toBen);
    expect(find.byType(ForwardToPage), findsOne);
  });

  testWidgets('Offers the communities in which the user can write', (
    tester,
  ) async {
    await begin(
      tester,
      _Places(
        communities: [
          _community(),
          rooms.communityIn(const CommunityState.invited(), id: 'invited'),
          rooms.communityIn(
            const CommunityState.left(),
            id: 'left',
            wasIn: true,
          ),
          rooms.communityIn(
            const CommunityState.member(),
            id: 'waiting',
            access: const ChannelAccess.waiting(
              wait: ChannelWait.chat(fallbackAtMs: 0),
            ),
          ),
          rooms.communityIn(
            const CommunityState.member(),
            id: 'news',
            channels: [
              rooms.channelIn('news', '群公告', kind: ChannelKind.announcement),
            ],
          ),
        ],
      ),
    );
    expect(keyStarting('forward.community.'), findsOne);
    // Who writes there has to know who reads it.
    expect(
      find.descendant(of: toHiking, matching: find.textContaining('端到端加密')),
      findsOne,
    );
  });

  testWidgets('Goes to the only channel straight away', (tester) async {
    final now = _Places(communities: [_community()]);
    await begin(tester, now);
    await choose(tester, toHiking);
    expect(find.text('周末爬山'), findsOne);
    expect(find.text('频道“综合聊天”'), findsOne);
    await tapOn(tester, send);
    expect(now.here.forwarded, [
      (
        messageId: 'text',
        to: const ForwardTarget.channel(
          communityId: rooms.hiking,
          key: 'general',
        ),
      ),
    ]);
    expect(find.text('已转发'), findsOne);
    expectBack();
  });

  testWidgets('Lets the owner choose the announcements as well', (
    tester,
  ) async {
    final now = _Places(communities: [_community(role: CommunityRole.owner)]);
    await begin(tester, now);
    await choose(tester, toHiking);
    expect(channel('news'), findsOne);
    expect(channel('general'), findsOne);
    // A text is no file.
    expect(channel('files'), findsNothing);
    await tapOn(tester, channel('news'));
    expect(find.text('频道“群公告”'), findsOne);
    await tapOn(tester, send);
    expect(
      now.here.forwarded.single.to,
      const ForwardTarget.channel(communityId: rooms.hiking, key: 'news'),
    );
    expectBack();
  });

  testWidgets('Offers the group files for files and pictures', (tester) async {
    for (final (message, fits) in [
      (_video(), true),
      (_picture(), true),
      (_voice, false),
    ]) {
      await begin(
        tester,
        _Places(messages: [message], communities: [_community()]),
        id: 'file',
      );
      await choose(tester, toHiking);
      expect(channel('files'), fits ? findsOne : findsNothing);
      expect(send, fits ? findsNothing : findsOne);
    }
  });

  testWidgets('Can go back to choose another place', (tester) async {
    final now = _Places();
    await begin(tester, now);
    await choose(tester, toBen);
    await goBack(tester);
    expect(toBen, findsOne);
    await tapOn(tester, find.byType(CloseButton));
    expectBack();
    expect(now.here.forwarded, isEmpty);
  });

  // Before it goes.

  testWidgets('Shows whom a message goes to, and what goes', (tester) async {
    final now = _Places()..toBen(route: _direct);
    await begin(tester, now);
    await choose(tester, toBen);
    expect(find.text('小本'), findsOne);
    expect(find.text(ben), findsOne);
    expect(find.text('周六早上七点，南门集合。'), findsOne);
    expect(find.text('只发内容，不带原来是谁写的、从哪里来的。'), findsOne);
    await tapOn(tester, send);
    expect(now.here.forwarded, [(messageId: 'text', to: toBenTarget)]);
    expect(find.text('已转发'), findsOne);
    expectBack();
  });

  testWidgets('Warns when nobody can take out where it was taken', (
    tester,
  ) async {
    for (final (message, warns) in [
      (_video(), true),
      // As another app has sent it.
      (_picture(name: 'IMG_0141.HEIC'), true),
      (_picture(name: 'IMG_0141.jpg'), false),
      (_picture(), false),
      (_voice, false),
    ]) {
      final now = _Places(messages: [message]);
      await begin(tester, now, id: 'file');
      await choose(tester, toBen);
      expect(
        find.textContaining('App 去不掉'),
        warns ? findsOneWidget : findsNothing,
        reason: '${message.content}',
      );
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('Warns before a message goes where everybody can read it', (
    tester,
  ) async {
    await begin(
      tester,
      _Places(communities: [_community(joinMode: JoinMode.open)]),
    );
    await choose(tester, toHiking);
    expect(find.text('任何人可加入，内容不加密'), findsOne);
    expect(find.textContaining('服务器也看得到'), findsOne);
  });

  testWidgets('Says why nothing can be sent there now', (tester) async {
    final now = _Places(communities: [_community()]);
    final there = now.communities.inside.channels['general'] = MockConversation(
      'room-general',
      state: talk.closed(const NoSendReason.mutedAll()),
    );
    await begin(tester, now);
    await choose(tester, toHiking);
    expect(find.text('已经全员禁言，只有群主和管理员能发言'), findsOne);
    expect(send, findsNothing);
    // Until it is lifted.
    there.current = MockConversation.openState;
    await talk.settle(tester);
    await tapOn(tester, send);
    expect(now.here.forwarded, hasLength(1));
  });

  testWidgets('Leads to what stops a private chat', (tester) async {
    await begin(
      tester,
      _Places(
        chats: [
          chatWith(id: 'ben', user: ben, alerts: [ChatAlert.identityChanged]),
        ],
      ),
    );
    await choose(tester, toBen);
    expect(send, findsNothing);
    await tapOn(tester, key('alert.identityChanged.open'));
    expect(find.byType(ContactPage), findsOne);
  });

  testWidgets('Tries again to open the conversation', (tester) async {
    final now = _Places(communities: [_community()]);
    now.communities.openError = talk.offline;
    await begin(tester, now);
    await choose(tester, toHiking);
    expect(send, findsNothing);
    now.communities.openError = null;
    await tapOn(tester, key('forward.open'));
    await tapOn(tester, send);
    expect(now.here.forwarded, hasLength(1));
  });

  testWidgets('Stays and says why a message did not go', (tester) async {
    final now = _Places();
    await begin(tester, now);
    await choose(tester, toBen);
    now.here.fetch = () async => throw talk.offline;
    await tapOn(tester, send);
    expect(find.textContaining('连不上服务器'), findsOne);
    expect(find.text('已转发'), findsNothing);
    now.here.fetch = null;
    await tapOn(tester, send);
    expect(now.here.forwarded, hasLength(1));
    expectBack();
  });

  testWidgets('Says so when the message is recalled meanwhile', (tester) async {
    final now = _Places();
    await begin(tester, now);
    await choose(tester, toBen);
    now.here.recallByOther('text');
    await talk.settle(tester);
    expect(find.text('这条消息已经不在了'), findsOne);
    expect(send, findsNothing);
  });

  // Files.

  testWidgets('Sends a file on that is on this phone', (tester) async {
    final now = _Places(
      messages: [_video(state: const AttachmentState.local())],
    )..toBen(route: _direct);
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    expect(find.text('山顶.mp4'), findsOne);
    expect(find.text('81.1 MB'), findsOne);
    expect(find.textContaining('大小不限'), findsOne);
    expect(find.textContaining('先下载'), findsNothing);
    await tapOn(tester, send);
    expect(now.here.forwarded, [(messageId: 'file', to: toBenTarget)]);
    expectBack();
  });

  testWidgets('Says when a photo or a video tells where it was taken', (
    tester,
  ) async {
    for (final (message, tells) in [
      (_video(), true),
      (
        talk.incoming(
          'file',
          '',
          content: MessageContent.file(
            file: _file(const AttachmentState.remote(), name: '路线图.pdf'),
          ),
        ),
        false,
      ),
      // The app takes it out of these.
      (_picture(), false),
    ]) {
      await begin(tester, _Places(messages: [message]), id: 'file');
      await choose(tester, toBen);
      expect(
        find.textContaining('照片和视频里常常写着拍摄的地点和时间'),
        tells ? findsOne : findsNothing,
      );
    }
  });

  testWidgets('Says of a voice message only whether it can go now', (
    tester,
  ) async {
    for (final (route, note) in [
      (const FileRoute(), '现在连不上对方的手机，语音等连上以后再发。'),
      (_direct, null),
      (_atMost(100 << 20), null),
    ]) {
      final now = _Places(messages: [_voice])..toBen(route: route);
      await begin(tester, now, id: 'file');
      await choose(tester, toBen);
      expect(find.text(['只发内容，不带原来是谁写的、从哪里来的。', ?note].join('\n')), findsOne);
    }
  });

  testWidgets('Brings a file to this phone first', (tester) async {
    final now = _Places(messages: [_video()])..toBen();
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    expect(find.textContaining('会先下载，再转发'), findsOne);
    expect(now.here.message('file'), _video());
    await tapOn(tester, send);
    expect(send, findsNothing);
    expect(find.textContaining('下载完就转发'), findsOne);
    expect(now.here.forwarded, isEmpty);
    now.here.finishTransfer('file');
    await talk.settle(tester);
    expect(now.here.forwarded, [(messageId: 'file', to: toBenTarget)]);
    expect(find.text('已转发'), findsOne);
    expectBack();
  });

  testWidgets('Waits for the phone of the peer', (tester) async {
    final now = _Places(
      messages: [_video(state: const AttachmentState.paused())],
    );
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    await tapOn(tester, send);
    expect(find.text('已暂停，对方打开 App 以后自动继续'), findsOne);
    now.here.finishTransfer('file');
    await talk.settle(tester);
    expect(now.here.forwarded, hasLength(1));
  });

  testWidgets('Says that the file does not come from somebody blocked', (
    tester,
  ) async {
    final now = _Places(
      messages: [_video(state: const AttachmentState.paused())],
    );
    await begin(tester, now, id: 'file');
    now.here.current = talk.closed(const NoSendReason.peerBlocked());
    await talk.settle(tester);
    await choose(tester, toBen);
    await tapOn(tester, send);
    expect(find.text('已暂停，取消拉黑以后自动继续'), findsOne);
  });

  testWidgets('Stops before the file goes on', (tester) async {
    final now = _Places(messages: [_video()]);
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    await tapOn(tester, send);
    await tapOn(tester, stop);
    expect(send, findsOne);
    // Whatever becomes of it, it does not go by itself.
    now.here.finishTransfer('file');
    await talk.settle(tester);
    expect(now.here.forwarded, isEmpty);
    await tapOn(tester, send);
    expect(now.here.forwarded, hasLength(1));
  });

  testWidgets('Sends nothing after the user has left', (tester) async {
    final now = _Places(messages: [_video()]);
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    await tapOn(tester, send);
    await goBack(tester);
    now.here.finishTransfer('file');
    await talk.settle(tester);
    expect(now.here.forwarded, isEmpty);
    expect(toBen, findsOne);
  });

  testWidgets('Tries again when the file does not come', (tester) async {
    final now = _Places(messages: [_video()]);
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    await tapOn(tester, send);
    now.here.finishTransfer('file', talk.offline);
    await talk.settle(tester);
    expect(find.textContaining('连不上服务器'), findsOne);
    await tapOn(tester, send);
    expect(find.textContaining('连不上服务器'), findsNothing);
    now.here.finishTransfer('file');
    await talk.settle(tester);
    expect(now.here.forwarded, hasLength(1));
    expectBack();
  });

  testWidgets('Says so when a file is not there any more', (tester) async {
    final now = _Places(messages: [_video()]);
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    now.here.changeMessage(
      'file',
      (_) => _video(state: const AttachmentState.gone()),
    );
    await talk.settle(tester);
    expect(find.text('文件已经不在了'), findsOne);
    expect(send, findsNothing);
  });

  testWidgets('Does not send a file that is too large for the way there', (
    tester,
  ) async {
    final now = _Places(messages: [_video(size: 300 << 20)]);
    final there = now.toBen(route: _atMost(100 << 20));
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    expect(find.textContaining('最大 100 MB'), findsOne);
    await tapOn(tester, send);
    expect(find.textContaining('文件太大'), findsOne);
    // It has not been fetched for nothing.
    expect(now.here.message('file')!.content, _video(size: 300 << 20).content);
    // The phone of the peer is there now.
    there.route = _direct;
    await tapOn(tester, send);
    now.here.finishTransfer('file');
    await talk.settle(tester);
    expect(now.here.forwarded, hasLength(1));
  });

  testWidgets('Takes a file whose size nobody gave', (tester) async {
    final now = _Places(
      messages: [_video(size: null, state: const AttachmentState.local())],
    )..toBen(route: _atMost(100 << 20));
    await begin(tester, now, id: 'file');
    await choose(tester, toBen);
    await tapOn(tester, send);
    expect(now.here.forwarded, hasLength(1));
  });

  // From where.

  testWidgets('Is not in the menu where there is nothing to send on', (
    tester,
  ) async {
    final now = _Places(
      messages: [
        talk.incoming('text', '在吗', actions: const [MessageAction.quote]),
        // Whatever may be done with it, nobody knows what it says.
        talk.incoming(
          'unreadable',
          '',
          content: const MessageContent.unreadable(
            reason: UnreadableReason.damaged,
          ),
        ),
        _video(state: const AttachmentState.gone()),
      ],
    );
    await pumpPage(tester, now.core, const PrivateChatPage(chatId: 'chat'));
    for (final id in ['text', 'unreadable', 'file']) {
      await tester.longPress(bubble(id));
      await talk.settle(tester);
      expect(find.text('引用'), findsOne);
      expect(find.text('转发'), findsNothing);
      await tapOn(tester, find.text('引用'));
    }
  });

  testWidgets('Goes from a channel to a private chat', (tester) async {
    final now = _Places(communities: [_community()]);
    final there = now.communities.inside.channels['general'] = MockConversation(
      'room-general',
      items: [item(talk.incoming('said', '下周见。'))],
    );
    await pumpPage(
      tester,
      now.core,
      const CommunityPage(communityId: rooms.hiking, channel: 'general'),
    );
    await talk.settle(tester);
    await forward(tester, 'said');
    await choose(tester, toBen);
    await tapOn(tester, send);
    expect(there.forwarded, [(messageId: 'said', to: toBenTarget)]);
    expect(find.byType(CommunityPage), findsOne);
    expect(find.byType(ForwardPage, skipOffstage: false), findsNothing);
  });

  testWidgets('Goes from the page of a picture and back to it', (tester) async {
    final now = _Places(messages: [_picture()]);
    now.here.thumbnailBytes['file'] = talk.demoPicture;
    now.here.mediaBytes['file'] = talk.demoPicture;
    await pumpPage(tester, now.core, const PrivateChatPage(chatId: 'chat'));
    await loadImages(tester);
    await tapOn(tester, key('message.image'));
    await tapOn(tester, key('image.forward'));
    await choose(tester, toBen);
    await tapOn(tester, send);
    expect(now.here.forwarded, [(messageId: 'file', to: toBenTarget)]);
    expect(find.byType(MessageImagePage), findsOne);
    expect(find.byType(ForwardPage, skipOffstage: false), findsNothing);
    expect(find.text('已转发'), findsOne);
  });

  testWidgets('The demo shows the message where it went', (tester) async {
    final core = demoCore(hasNews: false);
    await pumpPage(tester, core, PrivateChatPage(chatId: demoChat));
    await forward(tester, '$demoChat-8');
    final other = demoChats()
        .firstWhere((chat) => chat.peerUserId == DemoPerson.ada.id)
        .chatId;
    await choose(tester, key('forward.chat.$other'));
    await tapOn(tester, send);
    await pumpPage(tester, core, PrivateChatPage(chatId: other));
    expect(find.textContaining('老顾也去，他开车。'), findsOne);
  });
}
