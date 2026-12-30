// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the conversation share.

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/anchored_list.dart';
import 'package:usir_app/features/conversation/conversation_host.dart';
import 'package:usir_app/features/conversation/conversation_view.dart';
import 'package:usir_app/features/conversation/mentioning.dart';
import 'package:usir_app/shell/navigation.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

export 'package:usir_app/core_api/demo/demo_conversations.dart'
    show demoPicture;

export '../../support/page_goldens.dart';
export '../../support/taps.dart';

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

/// A conversation that remembers what the app has handed over.
class SendingConversation extends MockConversation {
  SendingConversation({super.items, super.state, super.route, super.fetch})
    : super('chat', clock: () => pictureTime.millisecondsSinceEpoch);

  final List<NewMessage> sent = [];

  /// What a message waits for before it is taken over, if anything.
  Completer<void>? taking;

  @override
  Future<String> send({required NewMessage message}) async {
    await taking?.future;
    final id = await super.send(message: message);
    sent.add(message);
    return id;
  }
}

/// An error of the network.
const offline = UsirError(
  kind: ErrorKind.network,
  code: 'USIR_CLIENT_NETWORK',
  message: 'mock error for tests',
);

/// The server has problems of its own.
const unwell = UsirError(
  kind: ErrorKind.unavailable,
  code: 'M_UNKNOWN',
  message: 'mock error for tests',
);

/// That nobody knows whether a message has reached its channel.
const unsure = UsirError(
  kind: ErrorKind.conflict,
  code: 'USIR_CHANNEL_MAY_BE_SENT',
  message: 'mock error for tests',
);

/// The server gave another file than the message tells of.
const notAsSent = UsirError(
  kind: ErrorKind.internal,
  code: 'USIR_FILE_NOT_AS_SENT',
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
  bool deletedByOperator = false,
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
  deletedByOperator: deletedByOperator,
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
  UnprovenReason? unproven,
  bool deletedByOperator = false,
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
  unproven: unproven,
  deletedByOperator: deletedByOperator,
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
ConversationState unread(int count, {int mentions = 0, NoSendReason? noSend}) =>
    ConversationState(
      noSend: noSend,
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
  Future<Mentioned?> Function(BuildContext context, {required bool everyone})?
  whom,
  bool offersEveryone = false,
  Forward? onForward = _forwardNowhere,
  void Function(BuildContext context, MessageView message)? onReport,
  ValueChanged<MessageView>? onWhyDeleted,
  Future<void> Function()? nudge,
}) => UsirPage.custom(
  title: channel ? '活动' : 'Ada',
  body: ConversationView(
    id: conversation.id,
    open: (_) async => conversation,
    start: start,
    showsSenders: channel,
    onSender: whom == null ? null : (context, sender) {},
    whom: whom,
    offersEveryone: offersEveryone,
    onForward: onForward,
    onReport: onReport,
    onWhyDeleted: onWhyDeleted == null
        ? null
        : (context, {required conversation, required message}) =>
              onWhyDeleted(message),
    nudge: nudge == null ? null : (_) => nudge(),
    notices: notices,
  ),
);

/// Every conversation of the app can send its messages on. How it goes on is
/// not up to it.
void _forwardNowhere(
  BuildContext context, {
  required MessageView message,
  required ShownMessages messages,
  required FileHost host,
}) {}

/// The app on a phone with an account that is in [phase] there.
MockUsirApp appIn([SessionPhase phase = SessionPhase.signedIn]) =>
    MockUsirApp(phone: MockPhone.regular(phase: phase));

/// Shows [page] of the app in Chinese, on top of another page, at
/// [pictureTime]. It runs on a [FakeSystem], which the test gets with
/// [systemOf]. The phone is logged in, unless [core] is of another one.
Future<void> pumpPage(WidgetTester tester, Widget page, {UsirApp? core}) =>
    withClock(Clock.fixed(pictureTime), () async {
      await tester.pumpWidget(
        UsirShell(
          // A new state every time.
          key: UniqueKey(),
          core: core ?? appIn(),
          system: FakeSystem(),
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
      // The app shows its pages once it knows that it is not locked.
      await tester.pump();
      await tester.tap(find.text('below'));
      await settle(tester);
    });

/// Finds the bubble of a message.
Finder bubble(String messageId) => key('bubble.$messageId');

/// Taps [target] in a message that may be above those on the screen.
Future<void> tapAbove(WidgetTester tester, Finder target) async {
  if (target.evaluate().isEmpty) {
    await tester.dragUntilVisible(
      target,
      find.byType(AnchoredList),
      const Offset(0, 100),
    );
  }
  await tapOn(tester, target);
}

/// Decodes the images on the screen, which takes real time.
Future<void> loadImages(WidgetTester tester) async {
  await tester.runAsync(() async {
    for (final element in find.byType(Image).evaluate()) {
      await precacheImage((element.widget as Image).image, element);
    }
  });
  await tester.pump();
}
