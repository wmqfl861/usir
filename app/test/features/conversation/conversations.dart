// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the conversation share.

import 'dart:convert';
import 'dart:typed_data';

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/conversation_view.dart';
import 'package:usir_app/shell/navigation.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/page_goldens.dart';

export '../../support/page_goldens.dart';

/// Members of a channel.
const ada = MessageSender(
  memberId: 'ada',
  name: 'Ada',
  role: CommunityRole.owner,
);
const ben = MessageSender(
  memberId: 'ben',
  name: '小本',
  role: CommunityRole.member,
);
const cleo = MessageSender(
  memberId: 'cleo',
  name: 'Cleo',
  role: CommunityRole.admin,
);

/// This account.
const me = MessageSender(memberId: 'me');

/// What the user may do with a message of another one.
const incomingActions = [
  MessageAction.quote,
  MessageAction.forward,
  MessageAction.report,
];

/// An error of the network.
const offline = UsirError(
  kind: ErrorKind.network,
  code: 'USIR_CLIENT_NETWORK',
  message: 'mock error for tests',
);

/// A message that came [ago] before the pictures.
MessageView incoming(
  String id,
  String text, {
  Duration ago = const Duration(minutes: 10),
  DateTime? at,
  MessageSender? sender = ada,
  MessageContent? content,
  List<Mention> mentions = const [],
  Quote? quote,
  UnprovenReason? unproven,
  MessagePath? path,
  bool mentionsMe = false,
  List<MessageAction> actions = incomingActions,
}) => MessageView(
  messageId: id,
  sender: sender,
  outgoing: false,
  sentAtMs: (at ?? pictureTime.subtract(ago)).millisecondsSinceEpoch,
  content: content ?? MessageContent.text(text: text, mentions: mentions),
  quote: quote,
  mentionsMe: mentionsMe,
  unproven: unproven,
  path: path,
  actions: actions,
);

/// A message that the user sent [ago] before the pictures.
MessageView outgoing(
  String id,
  String text, {
  Duration ago = const Duration(minutes: 10),
  DateTime? at,
  MessageContent? content,
  Quote? quote,
  SendState sending = const SendState.sent(),
  MessagePath? path,
  List<MessageAction>? actions,
}) => MessageView(
  messageId: id,
  sender: me,
  outgoing: true,
  sentAtMs: (at ?? pictureTime.subtract(ago)).millisecondsSinceEpoch,
  content: content ?? MessageContent.text(text: text, mentions: const []),
  quote: quote,
  mentionsMe: false,
  sending: sending,
  path: path,
  actions: actions ?? mockActions(sending),
);

/// An item for a message.
TimelineItem item(MessageView message) =>
    TimelineItem.message(message: message);

/// Something that happened [ago] before the pictures.
TimelineItem happened(
  String id,
  TimelineNote note, {
  Duration ago = const Duration(minutes: 10),
}) => TimelineItem.note(
  id: id,
  atMs: pictureTime.subtract(ago).millisecondsSinceEpoch,
  note: note,
);

/// Texts of others, the last one a minute before the pictures and each a
/// minute after the one before.
List<TimelineItem> chatter(int count, {MessageSender sender = ada}) => [
  for (var number = 1; number <= count; number++)
    item(
      incoming(
        '$number',
        'message $number',
        ago: Duration(minutes: count - number + 1),
        sender: sender,
      ),
    ),
];

/// The state with some messages that the user has not read.
ConversationState unread(int count, {int mentions = 0}) => ConversationState(
  unread: count,
  unreadMentions: mentions,
  mute: const MuteState(muted: false),
  mayMentionEveryone: false,
  otherAccounts: const [],
);

/// The state in which the user cannot send.
ConversationState closed(NoSendReason reason) => ConversationState(
  noSend: reason,
  unread: 0,
  unreadMentions: 0,
  mute: const MuteState(muted: false),
  mayMentionEveryone: false,
  otherAccounts: const [],
);

/// A page with [conversation].
Widget conversationPage(
  MockConversation conversation, {
  bool channel = false,
  WindowStart start = const WindowStart.firstUnread(),
  Widget? Function(BuildContext context, ConversationState state)? notices,
}) => UsirPage.custom(
  title: channel ? '活动' : 'Ada',
  body: ConversationView(
    id: conversation.id,
    open: (_) async => conversation,
    start: start,
    showsSenders: channel,
    notices: notices,
  ),
);

/// Shows [page] of the app in Chinese, on top of another page, at
/// [pictureTime].
Future<void> pumpPage(WidgetTester tester, Widget page) =>
    withClock(Clock.fixed(pictureTime), () async {
      await tester.pumpWidget(
        UsirShell(
          // A new state every time.
          key: UniqueKey(),
          core: MockUsirApp(),
          locale: const Locale('zh'),
          home: Scaffold(
            body: Builder(
              builder: (context) => Center(
                child: TextButton(
                  onPressed: () => openPage<void>(context, page),
                  child: const Text('below'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('below'));
      await settle(tester);
    });

/// Finds a widget by the text of its key.
Finder key(String name) => find.byKey(Key(name));

/// Finds the bubble of a message.
Finder bubble(String messageId) => key('bubble.$messageId');

/// Decodes the images on the screen, which takes real time.
Future<void> loadImages(WidgetTester tester) async {
  await tester.runAsync(() async {
    for (final element in find.byType(Image).evaluate()) {
      await precacheImage((element.widget as Image).image, element);
    }
  });
  await tester.pump();
}

/// A picture of a landscape, 160 by 120 pixels.
final Uint8List landscape = base64Decode(_landscape);
const _landscape =
    'iVBORw0KGgoAAAANSUhEUgAAAKAAAAB4CAMAAABCfAldAAAAFVBMVEWfyei01u7M5PTm8vr/02'
    'ZfmmI/eksEqx5HAAABR0lEQVR42u3WQW4DMQxDUbmxeP8jd1MgCTCZGduSzBT8awl4S5oppZRS'
    'SimlXurPyHmUxN65hb1zC3ufELa6+nHnT7bddyEU8Np3LhRQQAEFFFDAbwFqLPz/PfhB2IiAbd'
    'xXDGzDvmpgG/WVA9+Id87thzwBBRRQQAEFFPAbgH4YB9DP2wv0e20C+kj1QB+uEuhzVQF9vgqg'
    'L5YL9IiCgY9nHtUjMEvwhRItgxdJtBxenNCSeGFES+MFES3TF0E0d25hOnCVWABcI5YAnR64QK'
    'wCThPrgE4PnCOWAmeIxUDnAeJTBEBctw+I+20AYrRSIOYqAmKldCDWywQipiQgIosHIrpQIHKK'
    'AiKvCCByWwUivwUgqpoDorJxIKobAmJPxs27CcTGjJt3DcTujFp3CgRHRq07BoIqI7b9AcGdQU'
    'ABBRRQQOp+ATbY41ARPkHeAAAAAElFTkSuQmCC';
