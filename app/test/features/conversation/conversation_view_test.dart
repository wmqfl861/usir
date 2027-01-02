// SPDX-License-Identifier: AGPL-3.0-only

// What the user can do in a conversation, and what the page does by itself.

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/core_api/session.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/anchored_list.dart';
import 'package:usir_app/features/conversation/conversation_view.dart';
import 'package:usir_app/features/conversation/image_page.dart';
import 'package:usir_app/features/conversation/l10n/conversation_localizations.dart';
import 'package:usir_app/features/conversation/message_files.dart';
import 'package:usir_app/features/conversation/message_row.dart';
import 'package:usir_app/shell/navigation.dart';

import '../../support/clipboard.dart';
import '../../support/pictures.dart' show plainPicture, seePicture;
import 'conversations.dart';

MockConversation _conversation(
  List<TimelineItem> items, {
  String id = 'chat',
  ConversationState state = MockConversation.openState,
  Map<String, List<TimelineItem>> gaps = const {},
  HistoryStart start = const HistoryStart.beginning(),
  Future<void> Function()? fetch,
}) => MockConversation(
  id,
  items: items,
  state: state,
  gaps: gaps,
  start: start,
  fetch: fetch,
  clock: () => pictureTime.millisecondsSinceEpoch,
);

/// A conversation whose windows do not open while there is a [windowError].
class _LateConversation extends MockConversation {
  _LateConversation(List<TimelineItem> items) : super('late', items: items);

  UsirError? windowError;

  @override
  Future<MessageWindow> openWindow({required WindowStart start}) async {
    if (windowError case final error?) throw error;
    return super.openWindow(start: start);
  }
}

/// A conversation of which there is nothing on the phone. What it should
/// begin with did not come because of [error].
class _BareConversation extends MockConversation {
  _BareConversation(this.error) : super('bare');

  final UsirError error;

  @override
  Future<MessageWindow> openWindow({required WindowStart start}) async =>
      _BareWindow(error);
}

class _BareWindow with MockOpaque implements MessageWindow {
  _BareWindow(this.error);

  final UsirError error;

  @override
  Stream<List<TimelineDiff>> items() =>
      Stream.value(const [TimelineDiff.reset(items: [])]);

  @override
  Stream<WindowEdges> edges() => Stream.value(
    WindowEdges(
      older: WindowEdge.failed(error: error),
      newer: const WindowEdge.end(),
    ),
  );

  @override
  WindowPlace place() => const WindowPlace();

  @override
  Future<void> loadOlder() async {}

  @override
  Future<void> loadNewer() async {}

  @override
  Future<void> fillGap({required String gapId}) async {}
}

/// Says that a message was taken back while the user was about to do something
/// with it.
const _wentMeanwhile = '这条消息已经被撤回或者删除了';

/// The list of messages.
final _list = find.byType(AnchoredList);

/// The messages that stand out from the others.
List<String> _standOut(WidgetTester tester) => [
  for (final row in tester.widgetList<TimelineRowView>(
    find.byType(TimelineRowView),
  ))
    if (row.highlighted)
      if (row.row.item case TimelineItem_Message(:final message))
        message.messageId,
];

/// Moves the list by [distance]: down, towards older messages, when it is
/// positive.
Future<void> _scroll(WidgetTester tester, double distance) async {
  await tester.drag(_list, Offset(0, distance), warnIfMissed: false);
  await settle(tester);
}

final _field = find.byType(TextField);

Future<void> _tap(WidgetTester tester, Finder target) async {
  await tester.tap(target);
  await settle(tester);
}

/// Chooses [icon] from the menu of the message [messageId].
Future<void> _choose(
  WidgetTester tester,
  String messageId,
  IconData icon,
) async {
  await tester.longPress(bubble(messageId));
  await settle(tester);
  await _tap(tester, find.byIcon(icon));
}

/// The message that was sent last.
MessageView _last(MockConversation conversation) =>
    (conversation.items.last as TimelineItem_Message).message;

void main() {
  setUpAll(installThrowingCore);

  group('reading', () {
    testWidgets('begins at the first message that is new', (tester) async {
      final conversation = _conversation(chatter(80), state: unread(30));
      await pumpPage(tester, conversationPage(conversation));

      expect(key('timeline.new'), findsOneWidget);
      // The line is in the upper part of the page, with what came before.
      expect(
        tester.getTopLeft(key('timeline.new')).dy,
        inInclusiveRange(56, 300),
      );
      expect(bubble('50'), findsOneWidget);
      expect(bubble('51'), findsOneWidget);
      expect(bubble('80'), findsNothing);
      // What is on the screen counts as read, and the rest does not.
      await settle(tester);
      expect(conversation.current.unread, inInclusiveRange(10, 25));
    });

    testWidgets('begins where new messages are missing, until they are here', (
      tester,
    ) async {
      final all = chatter(80);
      final answer = Completer<void>();
      final conversation = _conversation(
        [
          ...all.take(30),
          const TimelineItem.gap(id: 'gap', state: GapState.open()),
          ...all.skip(76),
        ],
        gaps: {'gap': all.sublist(30, 76)},
        state: unread(4),
        fetch: () => answer.future,
      );
      await pumpPage(tester, conversationPage(conversation, channel: true));
      final line = tester.getTopLeft(key('timeline.new'));
      expect(line.dy, lessThan(tester.getTopLeft(bubble('77')).dy));
      expect(line.dy, greaterThan(tester.getTopLeft(bubble('30')).dy));
      // The user sees the last ones, and would lose track of the others if
      // those counted as read.
      expect(bubble('80').hitTestable(), findsOneWidget);
      await tester.pump(const Duration(seconds: 1));
      expect(conversation.current.unread, 4);

      answer.complete();
      await settle(tester);
      expect(tester.getTopLeft(key('timeline.new')), line);
      expect(bubble('31').hitTestable(), findsOneWidget);
      expect(bubble('77'), findsNothing);
      expect(conversation.current.unread, inInclusiveRange(38, 48));
    });

    testWidgets('begins there however many they are', (tester) async {
      final all = chatter(400);
      final conversation = _conversation(
        [
          ...all.take(30),
          const TimelineItem.gap(id: 'gap', state: GapState.open()),
          ...all.skip(380),
        ],
        gaps: {'gap': all.sublist(30, 380)},
        state: unread(20),
      );
      await pumpPage(tester, conversationPage(conversation, channel: true));
      await settle(tester);
      expect(key('timeline.new').hitTestable(), findsOneWidget);
      expect(bubble('30').hitTestable(), findsOneWidget);
      expect(bubble('31').hitTestable(), findsOneWidget);
      expect(conversation.current.unread, inInclusiveRange(350, 368));
    });

    testWidgets('begins at the end when nothing is new', (tester) async {
      await pumpPage(tester, conversationPage(_conversation(chatter(80))));

      expect(bubble('80').hitTestable(), findsOneWidget);
      expect(key('timeline.new'), findsNothing);
      expect(key('conversation.toEnd'), findsNothing);
    });

    testWidgets('begins at the message that it is asked for', (tester) async {
      final conversation = _conversation(chatter(400), state: unread(3));
      await pumpPage(
        tester,
        conversationPage(
          conversation,
          start: const WindowStart.message(messageId: '200'),
        ),
      );
      expect(bubble('200').hitTestable(), findsOneWidget);
      // It stands out for a moment.
      expect(_standOut(tester), ['200']);
      await tester.pump(const Duration(seconds: 2));
      expect(_standOut(tester), isEmpty);
      // The user has not come by what is new.
      expect(conversation.current.unread, 3);
    });

    testWidgets('begins as always when that message is gone, and says so', (
      tester,
    ) async {
      for (final (phase, noSend, text) in [
        (SessionPhase.signedIn, null, '找不到这条消息了'),
        (SessionPhase.readOnly, null, '这条消息不在这台手机上'),
        (SessionPhase.signedIn, const NoSendReason.archive(), '备份文件里没有这条消息'),
      ]) {
        final conversation = _conversation(
          chatter(80),
          state: unread(30, noSend: noSend),
        );
        await pumpPage(
          tester,
          conversationPage(
            conversation,
            start: const WindowStart.message(messageId: 'gone'),
          ),
          core: appIn(phase),
        );
        expect(find.text(text), findsOneWidget);
        expect(key('timeline.new').hitTestable(), findsOneWidget);
        expect(bubble('51').hitTestable(), findsOneWidget);
        expect(_standOut(tester), isEmpty);
      }
    });

    testWidgets('begins there after another try, too', (tester) async {
      final conversation = _LateConversation(chatter(400))
        ..windowError = offline;
      await pumpPage(
        tester,
        conversationPage(
          conversation,
          start: const WindowStart.message(messageId: '200'),
        ),
      );
      expect(find.text('找不到这条消息了'), findsNothing);
      conversation.windowError = null;
      await _tap(tester, key('page.retry'));
      expect(bubble('200').hitTestable(), findsOneWidget);
      expect(_standOut(tester), ['200']);
    });

    testWidgets('goes on while the user scrolls to the end', (tester) async {
      final conversation = _conversation(chatter(80), state: unread(30));
      await pumpPage(tester, conversationPage(conversation));
      while (conversation.current.unread > 0) {
        final before = conversation.current.unread;
        await _scroll(tester, -400);
        expect(conversation.current.unread, lessThan(before));
      }

      expect(bubble('80').hitTestable(), findsOneWidget);
      // The line stays until the page is opened again.
      await _scroll(tester, 3000);
      expect(conversation.current.unread, 0);
    });

    testWidgets('does not count behind another page', (tester) async {
      final conversation = _conversation(chatter(3));
      await pumpPage(tester, conversationPage(conversation));
      final page = tester.element(_list);
      unawaited(openPage<void>(page, const Scaffold(body: Text('above'))));
      await settle(tester);

      conversation.receive(incoming('new', '在吗', ago: Duration.zero));
      await settle(tester);
      expect(conversation.current.unread, 1);

      tester.state<NavigatorState>(find.byType(Navigator).first).pop();
      await settle(tester);
      expect(conversation.current.unread, 0);
    });

    testWidgets('does not count while another app is there', (tester) async {
      final conversation = _conversation(chatter(3));
      await pumpPage(tester, conversationPage(conversation));
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      addTearDown(
        () => tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        ),
      );

      conversation.receive(incoming('new', '在吗', ago: Duration.zero));
      await settle(tester);
      expect(conversation.current.unread, 1);

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await settle(tester);
      expect(conversation.current.unread, 0);
    });

    testWidgets('counts what was on the screen when the page closes', (
      tester,
    ) async {
      final conversation = _conversation(chatter(3));
      await pumpPage(tester, conversationPage(conversation));
      conversation.receive(incoming('new', '在吗', ago: Duration.zero));
      await tester.pump();
      await tester.pump();
      expect(conversation.current.unread, 1);

      tester.state<NavigatorState>(find.byType(Navigator).first).pop();
      await settle(tester);
      expect(conversation.current.unread, 0);
      expect(conversation.isDisposed, isTrue);
      expect(conversation.windows, isEmpty);
    });
  });

  group('messages', () {
    testWidgets('come into view while the user is at the end', (tester) async {
      final conversation = _conversation(chatter(40));
      await pumpPage(tester, conversationPage(conversation));
      conversation.receive(incoming('new', '在吗', ago: Duration.zero));
      await settle(tester);

      expect(bubble('new').hitTestable(), findsOneWidget);
      expect(conversation.current.unread, 0);
    });

    testWidgets('wait below while the user reads older ones', (tester) async {
      final conversation = _conversation(chatter(40));
      await pumpPage(tester, conversationPage(conversation));
      await _scroll(tester, 600);
      final place = tester.getTopLeft(bubble('25'));
      for (final id in ['a', 'b']) {
        conversation.receive(incoming(id, '在吗', ago: Duration.zero));
      }
      await settle(tester);

      expect(tester.getTopLeft(bubble('25')), place);
      expect(
        find.descendant(
          of: key('conversation.toEnd'),
          matching: find.text('2'),
        ),
        findsOneWidget,
      );
      expect(find.byTooltip('2 条未读，回到最新消息'), findsOneWidget);

      await _tap(tester, key('conversation.toEnd'));
      expect(bubble('b').hitTestable(), findsOneWidget);
      expect(conversation.current.unread, 0);
      expect(key('conversation.toEnd'), findsNothing);
    });

    testWidgets('come from further back as the user scrolls', (tester) async {
      final conversation = _conversation(chatter(1000));
      await pumpPage(tester, conversationPage(conversation));
      for (var turn = 0; turn < 60 && bubble('1').evaluate().isEmpty; turn++) {
        await _scroll(tester, 5000);
        final window = conversation.windows.single;
        expect(window.length, lessThanOrEqualTo(300));
        expect(find.byType(TimelineRowView).evaluate().length, lessThan(60));
      }
      expect(bubble('1'), findsOneWidget);
      expect(find.text('会话从这里开始'), findsOneWidget);

      // The window does not reach the end any more, so this opens another.
      await _tap(tester, key('conversation.toEnd'));
      expect(bubble('1000').hitTestable(), findsOneWidget);
      expect(conversation.windows, hasLength(1));
    });

    testWidgets('that did not come are fetched after a tap', (tester) async {
      UsirError? failure = offline;
      final conversation = _conversation(
        chatter(150),
        fetch: () async {
          if (failure case final error?) throw error;
        },
      );
      await pumpPage(tester, conversationPage(conversation));
      // Twice: the list first learns how long it is.
      await _scroll(tester, 10000);
      await _scroll(tester, 10000);
      expect(key('timeline.older').hitTestable(), findsOneWidget);
      expect(find.textContaining('没有取到更早的消息'), findsOneWidget);

      failure = null;
      final place = tester.getTopLeft(bubble('51'));
      await _tap(tester, key('timeline.older'));
      expect(tester.getTopLeft(bubble('51')), place);
      await _scroll(tester, 10000);
      expect(bubble('1'), findsOneWidget);
    });

    testWidgets('that are missing in the middle are filled in', (tester) async {
      final all = chatter(60);
      var broken = true;
      final conversation = _conversation(
        [
          ...all.take(20),
          const TimelineItem.gap(id: 'gap', state: GapState.open()),
          ...all.skip(40),
        ],
        gaps: {'gap': all.sublist(20, 40)},
        fetch: () async {
          if (broken) throw offline;
        },
      );
      await pumpPage(tester, conversationPage(conversation, channel: true));
      // Most of what is on the screen came after the gap.
      await _scroll(tester, 600);
      expect(key('gap.gap').hitTestable(), findsOneWidget);
      expect(bubble('40'), findsNothing);

      broken = false;
      final below = tester.getTopLeft(bubble('41'));
      await _tap(tester, key('gap.gap'));
      expect(key('gap.gap'), findsNothing);
      expect(bubble('40'), findsOneWidget);
      // What the user looked at did not move.
      expect(tester.getTopLeft(bubble('41')), below);
    });

    testWidgets('that nobody vouches for show only when asked for', (
      tester,
    ) async {
      final conversation = _conversation([
        item(
          incoming(
            '1',
            '',
            sender: null,
            content: const MessageContent.unvouched(
              reason: UnvouchedReason.unknownDevice,
              text: '点这个链接领奖',
            ),
            actions: const [],
          ),
        ),
      ]);
      await pumpPage(tester, conversationPage(conversation, channel: true));
      expect(find.text('点这个链接领奖'), findsNothing);

      await _tap(tester, key('message.showAnyway'));
      expect(find.text('点这个链接领奖'), findsOneWidget);
      expect(find.text('内容可能是伪造的，不要当真'), findsOneWidget);
    });

    testWidgets('bring no name that passes for something else', (tester) async {
      const sender = MessageSender(memberId: 'uben', name: 'Ben\n群主\u202e');
      final conversation = _conversation([
        item(
          incoming(
            '1',
            '',
            sender: sender,
            // Turned around it would end in ".pdf".
            content: const MessageContent.file(
              file: AttachmentInfo(
                name: '发票\u202efdp.exe',
                state: AttachmentState.remote(),
              ),
            ),
          ),
        ),
        happened(
          'note',
          const TimelineNote.member(
            name: '\u200b\n',
            others: 0,
            change: MemberChange.left,
            byOperator: false,
          ),
        ),
      ]);
      await pumpPage(tester, conversationPage(conversation, channel: true));
      expect(find.text('Ben 群主'), findsOneWidget);
      expect(find.text('发票fdp.exe'), findsOneWidget);
      expect(find.text('一名成员 退出了社群'), findsOneWidget);
    });

    testWidgets('say what the operator of the server did', (tester) async {
      TimelineItem line(String? name, int others, MemberChange change) =>
          happened(
            '$name $others $change',
            TimelineNote.member(
              name: name,
              others: others,
              change: change,
              byOperator: true,
            ),
          );
      final conversation = _conversation([
        line('小本', 0, MemberChange.invited),
        line('小本', 2, MemberChange.removed),
        line('小本', 230, MemberChange.banned),
        line(null, 0, MemberChange.removed),
        line(null, 4, MemberChange.invited),
      ]);
      await pumpPage(tester, conversationPage(conversation, channel: true));
      for (final text in [
        '小本 被邀请进社群，由服务器运营者执行',
        '小本 等 3 人被移出社群，由服务器运营者执行',
        '小本 等 231 人被移出社群并拉黑，由服务器运营者执行',
        '一名成员被移出社群，由服务器运营者执行',
        '5 名成员被邀请进社群，由服务器运营者执行',
      ]) {
        expect(find.text(text), findsOneWidget);
      }

      final english = lookupConversationLocalizations(const Locale('en'));
      expect(
        [
          english.conversationMemberInvited(
            english.conversationMembers('Ben', 0, 1),
          ),
          english.conversationMemberRemoved(
            english.conversationMembers('Ben', 2, 3),
          ),
          english.conversationMemberBanned(
            english.conversationMembersUnnamed(4),
          ),
        ],
        [
          'Ben was invited to the community',
          'Ben and 2 others were removed from the community',
          '4 members were banned from the community',
        ],
      );
    });

    testWidgets('say what the operator of the server deleted', (tester) async {
      final asked = <String>[];
      final conversation = _conversation([
        item(incoming('theirs', '扫码领奖', sender: ben)),
        item(outgoing('own', '扫码付定金')),
        item(incoming('kept', '低价出装备', sender: ben)),
        item(outgoing('mine', '收款码在这里')),
        item(outgoing('fine', '周六见')),
      ]);
      conversation
        ..deleteByOperator('theirs')
        ..deleteByOperator('own')
        ..deleteByOperator('kept', encrypted: true)
        ..deleteByOperator('mine', encrypted: true);
      // Somewhere the user could not ask it would not say that they can.
      await pumpPage(tester, conversationPage(conversation, channel: true));
      expect(find.text('服务器运营者删除了一条消息'), findsNWidgets(2));
      expect(key('message.why'), findsNothing);

      await pumpPage(
        tester,
        conversationPage(
          conversation,
          channel: true,
          onWhyDeleted: (message) => asked.add(message.messageId),
        ),
      );
      // It is gone, but for whoever wrote it.
      expect(find.text('服务器运营者删除了一条消息'), findsOneWidget);
      expect(find.text('服务器运营者删除了你的一条消息，点这里看为什么'), findsOneWidget);
      await _tap(tester, key('why.own'));
      // The phone keeps what is encrypted, and says so once for each.
      expect(find.text('低价出装备'), findsOneWidget);
      expect(find.text('收款码在这里'), findsOneWidget);
      expect(find.textContaining('这台手机上还留着'), findsNWidgets(2));
      await _tap(tester, key('message.why'));
      expect(asked, ['own', 'mine']);
    });

    testWidgets('say what happened in a private chat', (tester) async {
      await pumpPage(
        tester,
        conversationPage(
          _conversation([
            happened('1', const TimelineNote.chatStarted()),
            happened('2', const TimelineNote.peerConfirmed()),
            happened('3', const TimelineNote.peerLeft()),
            happened('4', const TimelineNote.serverBlocked()),
          ]),
        ),
      );
      for (final text in [
        '私聊已经建立，可以互相发消息了',
        '你确认了对方的新身份，之后的消息都发给新的身份',
        '对方退出了这段私聊',
        '你的服务器不再和对方的服务器来往，这段私聊结束了',
      ]) {
        expect(find.text(text), findsOneWidget);
      }
    });

    testWidgets('that are very long open on a page of their own', (
      tester,
    ) async {
      final text = '长' * 5000;
      final conversation = _conversation([item(incoming('1', text))]);
      await pumpPage(tester, conversationPage(conversation));
      expect(find.textContaining('长' * 5000), findsNothing);

      await _tap(tester, key('message.wholeText'));
      expect(find.text('消息全文'), findsOneWidget);
      expect(find.textContaining('长' * 5000), findsOneWidget);

      conversation.recallByOther('1');
      await settle(tester);
      expect(find.textContaining('长' * 100), findsNothing);
      expect(find.text(_wentMeanwhile), findsOneWidget);
    });

    testWidgets('that mention the user are a tap away', (tester) async {
      final items = chatter(80);
      final conversation = _conversation([
        ...items.take(59),
        item(
          incoming(
            '60',
            '@我 看这里',
            ago: const Duration(minutes: 21),
            mentionsMe: true,
          ),
        ),
        ...items.skip(60),
      ], state: unread(60, mentions: 1));
      await pumpPage(tester, conversationPage(conversation, channel: true));
      expect(bubble('60'), findsNothing);

      await _tap(tester, key('conversation.toMention'));
      expect(bubble('60').hitTestable(), findsOneWidget);
      expect(conversation.current.unreadMentions, 0);
      expect(key('conversation.toMention'), findsNothing);
    });
  });

  group('writing', () {
    testWidgets('sends the text and shows it at the end', (tester) async {
      final conversation = _conversation(chatter(40));
      await pumpPage(tester, conversationPage(conversation));
      await _scroll(tester, 600);
      expect(key('input.send'), findsNothing);

      await tester.enterText(_field, '  我到了\n');
      await tester.pump();
      await _tap(tester, key('input.send'));

      final sent = _last(conversation);
      expect(
        sent.content,
        const MessageContent.text(text: '我到了', mentions: []),
      );
      expect(bubble(sent.messageId).hitTestable(), findsOneWidget);
      expect(tester.widget<TextField>(_field).controller!.text, isEmpty);
      expect(await conversation.draft(), isNull);
    });

    testWidgets('sends nothing but spaces to nobody', (tester) async {
      await pumpPage(tester, conversationPage(_conversation(chatter(1))));
      await tester.enterText(_field, ' \n ');
      await tester.pump();

      expect(key('input.send'), findsNothing);
    });

    testWidgets('puts back what could not be sent, and says why', (
      tester,
    ) async {
      final conversation = _conversation(chatter(3))
        ..refusal = const UsirError(
          kind: ErrorKind.internal,
          code: 'USIR_ARCHIVE_STORAGE_FULL',
          message: '',
        );
      await pumpPage(tester, conversationPage(conversation));
      await _choose(tester, '3', Icons.format_quote);
      await tester.enterText(_field, '我到了');
      await tester.pump();
      await _tap(tester, key('input.send'));

      expect(find.textContaining('手机的存储空间不够了'), findsOneWidget);
      expect(tester.widget<TextField>(_field).controller!.text, '我到了');
      expect(key('input.cancelReply'), findsOneWidget);
      expect(conversation.items, hasLength(3));

      conversation.refusal = null;
      await _tap(tester, key('input.send'));
      expect(find.textContaining('手机的存储空间不够了'), findsNothing);
      expect(_last(conversation).quote?.messageId, '3');
    });

    testWidgets('says when a text is too long', (tester) async {
      await pumpPage(tester, conversationPage(_conversation(chatter(1))));
      // Two units, one character.
      await tester.enterText(_field, '😀' * 10000);
      await tester.pump();
      expect(key('input.tooLong'), findsNothing);

      await tester.enterText(_field, '😀' * 10012);
      await tester.pump();
      expect(find.text('最多 10000 个字，现在多了 12 个。'), findsOneWidget);
      expect(tester.widget<IconButton>(key('input.send')).onPressed, isNull);
    });

    testWidgets('answers a message as it is now', (tester) async {
      final conversation = _conversation(chatter(3));
      await pumpPage(tester, conversationPage(conversation));
      await _choose(tester, '2', Icons.format_quote);
      // Above the field, and in the list.
      expect(find.text('message 2'), findsNWidgets(2));

      conversation.recallByOther('2');
      await settle(tester);
      expect(find.text('message 2'), findsNothing);
      expect(find.text('回复 Ada'), findsOneWidget);
      expect(find.text('[已撤回]'), findsOneWidget);
    });

    testWidgets('keeps a draft', (tester) async {
      final conversation = _conversation(chatter(3));
      await pumpPage(tester, conversationPage(conversation));
      await _choose(tester, '2', Icons.format_quote);
      await tester.enterText(_field, '写到一半');
      await tester.pump();
      tester.state<NavigatorState>(find.byType(Navigator).first).pop();
      await settle(tester);

      final draft = await conversation.draft();
      expect(draft?.text, '写到一半');
      expect(draft?.replyTo, '2');
    });

    testWidgets('goes on with a draft', (tester) async {
      final conversation = _conversation(chatter(3));
      await conversation.saveDraft(
        draft: const Draft(text: '写到一半', mentions: [], replyTo: '2'),
      );
      await pumpPage(tester, conversationPage(conversation));

      expect(tester.widget<TextField>(_field).controller!.text, '写到一半');
      expect(find.text('回复 Ada'), findsOneWidget);
      // Above the field, and in the list.
      expect(find.text('message 2'), findsNWidgets(2));

      await _tap(tester, key('input.cancelReply'));
      await _tap(tester, key('input.send'));
      expect(_last(conversation).quote, isNull);
      expect(await conversation.draft(), isNull);
    });
  });

  group('emoji', () {
    Future<TextEditingController> open(WidgetTester tester) async {
      await pumpPage(tester, conversationPage(_conversation(chatter(1))));
      await tester.enterText(_field, '你好');
      final text = tester.widget<TextField>(_field).controller!;
      text.selection = const TextSelection.collapsed(offset: 1);
      await _tap(tester, key('input.emoji'));
      return text;
    }

    testWidgets('go where the cursor is', (tester) async {
      final text = await open(tester);
      expect(tester.testTextInput.isVisible, isFalse);

      await _tap(tester, key('emoji.😀'));
      await _tap(tester, key('emoji.😁'));
      expect(text.text, '你😀😁好');

      // Whole characters go, however many units they have.
      await _tap(tester, key('emoji.delete'));
      expect(text.text, '你😀好');
      await _tap(tester, key('emoji.delete'));
      await _tap(tester, key('emoji.delete'));
      expect(text.text, '好');
      await _tap(tester, key('emoji.delete'));
      expect(text.text, '好');
    });

    testWidgets('take the place of what is selected', (tester) async {
      final text = await open(tester);
      text.selection = const TextSelection(baseOffset: 0, extentOffset: 2);
      await _tap(tester, key('emoji.😀'));
      expect(text.text, '😀');
    });

    testWidgets('come in groups', (tester) async {
      await open(tester);
      await _tap(tester, key('emojiGroup.food'));
      expect(key('emoji.😀'), findsNothing);
      expect(key('emoji.🍎'), findsOneWidget);
    });

    testWidgets('come while the keyboard slides away', (tester) async {
      addTearDown(tester.view.reset);
      tester.view.devicePixelRatio = 1;
      Future<void> keyboard(double height) async {
        tester.view.viewInsets = FakeViewPadding(bottom: height);
        await tester.pump();
      }

      await keyboard(250);
      await open(tester);
      final place = tester.getRect(_field);
      for (final height in [240.0, 200.0, 100.0, 0.0]) {
        await keyboard(height);
        expect(tester.getRect(_field), place);
      }
      expect(key('emoji.delete').hitTestable(), findsOneWidget);
    });

    testWidgets('go away with the back button and for the keyboard', (
      tester,
    ) async {
      await open(tester);
      await tester.binding.handlePopRoute();
      await settle(tester);
      expect(key('emoji.delete'), findsNothing);
      expect(_field, findsOneWidget);

      await _tap(tester, key('input.emoji'));
      expect(key('emoji.delete'), findsOneWidget);
      await _tap(tester, _field);
      expect(key('emoji.delete'), findsNothing);
      expect(tester.testTextInput.isVisible, isTrue);
    });
  });

  group('the menu of a message', () {
    testWidgets('copies the text', (tester) async {
      String? copied;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            copied = (call.arguments as Map)['text'] as String;
          }
          return null;
        },
      );
      await pumpPage(tester, conversationPage(_conversation(chatter(2))));
      await _choose(tester, '1', Icons.copy);

      expect(copied, 'message 1');
    });

    testWidgets('quotes, and the quote leads back', (tester) async {
      final conversation = _conversation(chatter(400));
      await pumpPage(tester, conversationPage(conversation));
      await _choose(tester, '395', Icons.format_quote);
      await tester.enterText(_field, '同意');
      await tester.pump();
      await _tap(tester, key('input.send'));
      final sent = _last(conversation).messageId;
      final quote = find.descendant(
        of: bubble(sent),
        matching: key('message.quote'),
      );
      expect(
        find.descendant(of: quote, matching: find.text('message 395')),
        findsOneWidget,
      );

      // One that is loaded.
      await _tap(tester, quote);
      expect(bubble('395').hitTestable(), findsOneWidget);
      expect(conversation.windows.single.length, 101);
    });

    testWidgets('screen readers tell a quote from the answer', (tester) async {
      final semantics = tester.ensureSemantics();
      Quote quote({required bool outgoing}) => Quote(
        messageId: '1',
        quoted: QuotedMessage(
          outgoing: outgoing,
          kind: PreviewKind.text,
          text: '周六去吗',
        ),
      );
      final conversation = _conversation([
        item(incoming('1', '周六去吗')),
        item(incoming('2', '去', quote: quote(outgoing: false))),
        item(incoming('3', '我也去', quote: quote(outgoing: true))),
        item(incoming('4', '好', quote: const Quote(messageId: '1'))),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      // In one go: who it is, the quote, the answer, and when.
      Finder read(String text) =>
          find.bySemanticsLabel(RegExp('^Ada\n${RegExp.escape(text)}\n'));
      expect(read('引用我的话：周六去吗\n我也去'), findsOneWidget);
      expect(read('看不到原来的消息\n好'), findsOneWidget);

      final node = tester.getSemantics(read('引用对方的话：周六去吗\n去'));
      tester.binding.performSemanticsAction(
        SemanticsActionEvent(
          type: SemanticsAction.tap,
          nodeId: node.id,
          viewId: tester.view.viewId,
        ),
      );
      await tester.pump();
      expect(_standOut(tester), ['1']);
      await settle(tester);
      await tester.pump(const Duration(seconds: 2));
      semantics.dispose();
    });

    testWidgets('quotes one that is far away', (tester) async {
      final conversation = _conversation([
        ...chatter(400),
        item(
          incoming(
            'answer',
            '同意',
            ago: Duration.zero,
            quote: const Quote(messageId: '7'),
          ),
        ),
        item(
          incoming(
            'gone',
            '同意',
            ago: Duration.zero,
            quote: const Quote(messageId: 'nowhere'),
          ),
        ),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      Finder quoteIn(String id) =>
          find.descendant(of: bubble(id), matching: key('message.quote'));

      await _tap(tester, quoteIn('gone'));
      expect(find.text('找不到这条消息了'), findsOneWidget);
      expect(bubble('gone').hitTestable(), findsOneWidget);

      await _tap(tester, quoteIn('answer'));
      expect(bubble('7').hitTestable(), findsOneWidget);
      expect(conversation.windows, hasLength(1));
    });

    testWidgets('recalls, after a question', (tester) async {
      final conversation = _conversation([
        ...chatter(2),
        item(outgoing('own', '发错了', ago: Duration.zero)),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      await _choose(tester, 'own', Icons.undo);
      expect(find.text('撤回这条消息？'), findsOneWidget);
      await _tap(tester, find.text('取消'));
      expect(find.text('发错了'), findsOneWidget);

      await _choose(tester, 'own', Icons.undo);
      await _tap(tester, key('dialog.confirm'));
      expect(find.text('发错了'), findsNothing);
      expect(find.text('你撤回了一条消息'), findsOneWidget);
    });

    testWidgets('recalls what never left without a question', (tester) async {
      final conversation = _conversation([
        item(
          outgoing(
            'own',
            '发错了',
            sending: const SendState.waiting(reason: WaitReason.peerChoice),
          ),
        ),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      await _choose(tester, 'own', Icons.undo);

      expect(conversation.items, isEmpty);
      expect(find.text('还没有消息'), findsOneWidget);
    });

    testWidgets('asks before it recalls what may be there', (tester) async {
      final conversation = _conversation([
        item(
          outgoing(
            'own',
            '发错了',
            sending: const SendState.failed(error: unsure),
          ),
        ),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      await _choose(tester, 'own', Icons.undo);
      expect(find.text('撤回这条消息？'), findsOneWidget);
      await _tap(tester, find.text('取消'));
      expect(find.text('发错了'), findsOneWidget);
    });

    testWidgets('leaves alone what goes while the menu is open', (
      tester,
    ) async {
      final copied = watchClipboard(tester);
      final conversation = _conversation(chatter(3));
      await pumpPage(tester, conversationPage(conversation));
      await tester.longPress(bubble('2'));
      await settle(tester);
      conversation.recallByOther('2');
      await settle(tester);

      await _tap(tester, find.byIcon(Icons.copy));
      expect(copied, isEmpty);
      expect(find.text(_wentMeanwhile), findsOneWidget);
    });

    testWidgets('deletes for everyone', (tester) async {
      final conversation = _conversation([
        item(
          incoming(
            '1',
            '广告',
            sender: ben,
            actions: const [...incomingActions, MessageAction.delete],
          ),
        ),
      ]);
      await pumpPage(tester, conversationPage(conversation, channel: true));
      await _choose(tester, '1', Icons.delete_outline);
      await _tap(tester, key('dialog.confirm'));

      expect(find.text('管理员删除了一条消息'), findsOneWidget);
    });

    testWidgets('reports what others wrote, where there is a way', (
      tester,
    ) async {
      final reported = <String>[];
      final conversation = _conversation([
        item(incoming('1', '低价出全套登山装备')),
        item(outgoing('own', '不用了', ago: Duration.zero)),
      ]);
      await pumpPage(
        tester,
        conversationPage(
          conversation,
          onReport: (context, message) => reported.add(message.messageId),
        ),
      );
      await _choose(tester, '1', Icons.flag_outlined);
      expect(reported, ['1']);
      await tester.longPress(bubble('own'));
      await settle(tester);
      expect(find.byIcon(Icons.undo), findsOneWidget);
      expect(find.byIcon(Icons.flag_outlined), findsNothing);

      await pumpPage(tester, conversationPage(conversation));
      await tester.longPress(bubble('1'));
      await settle(tester);
      expect(find.byIcon(Icons.shortcut), findsOneWidget);
      expect(find.byIcon(Icons.flag_outlined), findsNothing);
    });

    testWidgets('does not open for a message that allows nothing', (
      tester,
    ) async {
      final conversation = _conversation([
        item(
          incoming(
            '1',
            '',
            content: const MessageContent.unknown(),
            actions: const [],
          ),
        ),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      await tester.longPress(bubble('1'));
      await settle(tester);

      expect(find.byType(BottomSheet), findsNothing);
    });

    testWidgets('says why something did not work', (tester) async {
      final conversation = _conversation([
        item(
          incoming(
            '1',
            '广告',
            actions: const [...incomingActions, MessageAction.delete],
          ),
        ),
      ], fetch: () async => throw offline);
      await pumpPage(tester, conversationPage(conversation, channel: true));
      await _choose(tester, '1', Icons.delete_outline);
      await _tap(tester, key('dialog.confirm'));
      expect(find.text('连不上服务器。请检查网络，再试一次。'), findsOneWidget);
      expect(find.text('广告'), findsOneWidget);

      await _tap(tester, key('conversation.closeError'));
      expect(find.text('连不上服务器。请检查网络，再试一次。'), findsNothing);
    });
  });

  group('a message on its way', () {
    Future<MockConversation> show(
      WidgetTester tester,
      SendState sending,
    ) async {
      final conversation = _conversation([
        item(outgoing('own', '在路上了', sending: sending)),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      return conversation;
    }

    testWidgets('asks whether it may go through the server', (tester) async {
      final conversation = await show(tester, const SendState.asksForServer());
      expect(find.textContaining('允许这一条经服务器转交吗'), findsOneWidget);

      await _tap(tester, key('message.wait'));
      expect(
        conversation.message('own')!.sending,
        const SendState.waiting(reason: WaitReason.myChoice),
      );
      expect(find.text('待发送'), findsOneWidget);
      expect(key('message.wait'), findsNothing);

      // The user can still change their mind.
      await _tap(tester, key('message.allow'));
      expect(conversation.message('own')!.sending, const SendState.sending());
      expect(key('message.allow'), findsNothing);
    });

    for (final (reason, text) in [
      (WaitReason.peerChoice, '而且选了“绝不使用服务器”'),
      (WaitReason.bothChoices, '你们都选了“绝不使用服务器”'),
      (WaitReason.peerChoiceUnknown, '还不知道对方是不是选了“绝不使用服务器”'),
      (WaitReason.network, '连不上服务器'),
      (WaitReason.peerIdentity, '对方的身份还没有确认'),
      (WaitReason.largeFile, '超过了服务器能收的大小'),
      (WaitReason.peerDownload, '还没有下载文件'),
    ]) {
      testWidgets('waits without a question: ${reason.name}', (tester) async {
        await show(tester, SendState.waiting(reason: reason));

        expect(find.textContaining(text), findsOneWidget);
        expect(key('message.allow'), findsNothing);
        expect(key('message.wait'), findsNothing);
        expect(key('message.sendNow'), findsNothing);
      });
    }

    testWidgets('from a backup goes when the user says so', (tester) async {
      final conversation = await show(
        tester,
        const SendState.waiting(reason: WaitReason.fromBackup),
      );
      await _tap(tester, key('message.sendNow'));

      expect(conversation.message('own')!.sending, const SendState.sending());
    });

    testWidgets('that failed goes once more', (tester) async {
      final conversation = await show(
        tester,
        const SendState.failed(error: offline),
      );
      expect(find.text('连不上服务器。请检查网络，再试一次。'), findsOneWidget);
      await _tap(tester, find.text('重试'));

      expect(conversation.message('own')!.sending, const SendState.sending());
    });

    testWidgets('that may be there goes as another one', (tester) async {
      final conversation = await show(
        tester,
        const SendState.failed(error: unsure),
      );
      expect(find.text('可能已发出'), findsOneWidget);
      expect(find.text('发送失败'), findsNothing);
      expect(find.text('重试'), findsNothing);
      // The menu calls it the same as the button below the message.
      await tester.longPress(bubble('own'));
      await settle(tester);
      expect(find.text('再发一次'), findsNWidgets(2));
      await _tap(tester, find.byIcon(Icons.send_outlined));

      expect(conversation.message('own')!.sending, const SendState.sending());
      expect(find.text('再发一次'), findsNothing);
    });

    testWidgets('whose file is not on this phone says so', (tester) async {
      const failed = SendState.failed(error: MockErrors.notFound);
      const file = MessageContent.file(
        file: AttachmentInfo(state: AttachmentState.gone()),
      );
      final conversation = _conversation([
        item(outgoing('text', '在路上了', sending: failed)),
        item(incoming('hers', '好')),
        item(outgoing('file', '', content: file, sending: failed)),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      double height(Finder found) => tester.getCenter(found).dy;
      final between = height(bubble('hers'));
      final ofText = height(find.text('没有找到，可能已经被删除。'));
      final ofFile = height(find.text('它的文件不在这台手机上，所以发不出去。'));
      expect(ofText, lessThan(between));
      expect(ofFile, greaterThan(between));
    });

    testWidgets('says how far it is', (tester) async {
      final conversation = await show(tester, const SendState.sending());
      expect(find.text('发送中'), findsOneWidget);

      conversation.setSending(
        'own',
        const SendState.sent(),
        path: MessagePath.server,
      );
      await settle(tester);
      expect(find.text('已发出'), findsOneWidget);
      expect(find.text('经服务器'), findsOneWidget);

      conversation.setSending(
        'own',
        const SendState.delivered(),
        path: MessagePath.server,
      );
      await settle(tester);
      expect(find.text('已送达'), findsOneWidget);
    });
  });

  group('asking the peer to open the app', () {
    const waiting = SendState.waiting(reason: WaitReason.peerChoice);
    final button = key('message.nudge');

    /// Two messages wait for the peer, who is asked with [nudge].
    Future<MockConversation> show(
      WidgetTester tester, {
      Future<void> Function()? nudge,
      ConversationState state = MockConversation.openState,
    }) async {
      final conversation = _conversation([
        item(outgoing('1', '到了吗', sending: waiting)),
        item(outgoing('2', '我在门口', sending: const SendState.asksForServer())),
      ], state: state);
      await pumpPage(tester, conversationPage(conversation, nudge: nudge));
      return conversation;
    }

    testWidgets('sends a reminder once the user knows what it is', (
      tester,
    ) async {
      var sent = 0;
      await show(tester, nudge: () async => sent++);
      // One for all that waits, and it is below the last of it.
      expect(button, findsOneWidget);
      expect(
        tester.getTopLeft(button).dy,
        greaterThan(tester.getBottomLeft(bubble('2')).dy),
      );

      await _tap(tester, button);
      expect(find.text('叫对方打开 App？'), findsOneWidget);
      expect(find.textContaining('不带消息内容'), findsOneWidget);
      expect(find.textContaining('经过服务器和手机系统的推送'), findsOneWidget);
      await _tap(tester, find.text('取消'));
      expect(sent, 0);
      expect(find.text('叫对方上线'), findsOneWidget);

      await withClock(Clock.fixed(pictureTime), () => _tap(tester, button));
      await _tap(tester, key('dialog.confirm'));
      expect(sent, 1);
      // No word about whether the other phone has it.
      expect(find.text('提醒发出去了'), findsOneWidget);
      expect(find.text('14:30 叫过对方'), findsOneWidget);
      expect(find.text('再叫一次'), findsOneWidget);
    });

    testWidgets('holds nothing up while it is on its way', (tester) async {
      final answer = Completer<void>();
      final conversation = await show(tester, nudge: () => answer.future);
      await _tap(tester, button);
      await tester.tap(key('dialog.confirm'));
      await tester.pump(const Duration(seconds: 1));
      expect(tester.widget<UsirButton>(button).busy, isTrue);

      await tester.tap(key('message.allow'));
      await tester.pump(const Duration(seconds: 1));
      expect(conversation.message('2')!.sending, const SendState.sending());

      answer.complete();
      await settle(tester);
      expect(tester.widget<UsirButton>(button).busy, isFalse);
      expect(find.text('再叫一次'), findsOneWidget);
    });

    testWidgets('says why it did not go', (tester) async {
      await show(tester, nudge: () async => throw offline);
      await _tap(tester, button);
      await _tap(tester, key('dialog.confirm'));
      expect(find.text('连不上服务器。请检查网络，再试一次。'), findsOneWidget);
      expect(find.text('提醒发出去了'), findsNothing);
      expect(find.text('叫对方上线'), findsOneWidget);
    });

    testWidgets('ends with the page', (tester) async {
      final answer = Completer<void>();
      await show(tester, nudge: () => answer.future);
      await _tap(tester, button);
      await tester.tap(key('dialog.confirm'));
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpWidget(const SizedBox());
      answer.complete();
      await tester.pump();
      expect(tester.takeException(), isNull);
    });

    testWidgets('is there only where it can help', (tester) async {
      await show(tester);
      expect(button, findsNothing);

      final conversation = await show(tester, nudge: () async {});
      for (final id in ['1', '2']) {
        conversation.setSending(id, const SendState.delivered());
      }
      await settle(tester);
      expect(button, findsNothing);

      // With an alert about who the peer is nobody is asked.
      await show(
        tester,
        nudge: () async {},
        state: closed(
          const NoSendReason.chatAlert(alert: ChatAlert.identityChanged),
        ),
      );
      expect(button, findsNothing);
    });
  });

  group('when the user cannot write', () {
    for (final (name, reason, text) in [
      ('only admins', const NoSendReason.adminsOnly(), '只有群主和管理员能在这个频道发言'),
      ('all muted', const NoSendReason.mutedAll(), '已经全员禁言，只有群主和管理员能发言'),
      (
        'muted',
        NoSendReason.muted(
          untilMs: DateTime(2026, 7, 2, 14, 30).millisecondsSinceEpoch,
        ),
        '你被禁言了，2026年7月2日 14:30 之后可以发言',
      ),
      (
        'being closed',
        NoSendReason.communityClosing(
          dissolvesAtMs: DateTime(2026, 7, 2, 14, 30).millisecondsSinceEpoch,
        ),
        '社群正在关闭，不能再发言',
      ),
      ('not in it', const NoSendReason.notInChannel(), '你不在这个频道里，不能发言'),
      ('read-only', const NoSendReason.accountReadOnly(), '这台手机现在只能查看，不能发送。'),
      ('a backup', const NoSendReason.archive(), '这是备份文件里的会话，只能查看。'),
      ('not active', const NoSendReason.chatNotActive(), '现在不能在这里发消息。'),
    ]) {
      testWidgets('a line says why: $name', (tester) async {
        await pumpPage(
          tester,
          conversationPage(_conversation(chatter(2), state: closed(reason))),
        );

        expect(find.text(text), findsOneWidget);
        expect(_field, findsNothing);
        expect(bubble('2'), findsOneWidget);
      });
    }

    testWidgets('it is the operator who suspended the account', (tester) async {
      const readOnly = NoSendReason.accountReadOnly();
      final core = MockUsirApp()..phone.suspend(MockPhone.suspension());
      await pumpPage(
        tester,
        conversationPage(_conversation(chatter(2), state: closed(readOnly))),
        core: core,
      );
      expect(find.text('服务器的运营者暂停了你的账号，现在不能发送。'), findsOneWidget);
      expect(_field, findsNothing);
      core.phone.suspend(null);
      await settle(tester);
      expect(find.text('服务器的运营者暂停了你的账号，现在不能发送。'), findsNothing);
    });

    testWidgets('what was written is there again afterwards', (tester) async {
      final conversation = _conversation(chatter(2));
      await pumpPage(tester, conversationPage(conversation));
      await tester.enterText(_field, '写到一半');
      conversation.current = closed(const NoSendReason.mutedAll());
      await settle(tester);
      expect(_field, findsNothing);

      conversation.current = MockConversation.openState;
      await settle(tester);
      expect(tester.widget<TextField>(_field).controller!.text, '写到一半');
    });
  });

  group('attachments', () {
    MessageView file(AttachmentState state) => incoming(
      'file',
      '',
      content: MessageContent.file(
        file: AttachmentInfo(
          name: '装备清单.xlsx',
          size: BigInt.from(2 * 1024 * 1024),
          state: state,
        ),
      ),
    );

    testWidgets('come and stop when the user says so', (tester) async {
      final conversation = _conversation([
        item(file(const AttachmentState.remote())),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      expect(find.text('2 MB'), findsOneWidget);

      await _tap(tester, key('message.download'));
      expect(key('message.cancelDownload'), findsOneWidget);
      await _tap(tester, key('message.cancelDownload'));
      expect(key('message.download'), findsOneWidget);

      await _tap(tester, key('message.download'));
      conversation.finishTransfer('file', offline);
      await settle(tester);
      expect(find.text('没有下载成功'), findsOneWidget);

      await _tap(tester, key('message.download'));
      conversation.finishTransfer('file');
      await settle(tester);
      expect(key('message.download'), findsNothing);
      expect(find.text('2 MB'), findsOneWidget);
    });

    testWidgets('say why they did not come when that matters', (tester) async {
      for (final (error, text) in [
        (offline, '没有下载成功'),
        (MockErrors.storageFull, '没有下载成功，手机的空间不够了'),
        (notAsSent, '没有下载成功，服务器给的和发送者发的不一样'),
      ]) {
        final conversation = _conversation([
          item(file(AttachmentState.failed(error: error))),
        ]);
        await pumpPage(tester, conversationPage(conversation));
        expect(find.text(text), findsOneWidget);
      }
    });

    testWidgets('say what they wait for that only the peer has', (
      tester,
    ) async {
      final conversation = _conversation([
        item(file(const AttachmentState.paused())),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      for (final (noSend, text) in [
        (null, '已暂停，对方打开 App 以后自动继续'),
        (const NoSendReason.peerBlocked(), '已暂停，取消拉黑以后自动继续'),
        (
          const NoSendReason.chatAlert(alert: ChatAlert.identityChanged),
          '已暂停，确认对方的身份以后自动继续',
        ),
        (const NoSendReason.accountReadOnly(), '已暂停，对方打开 App 以后自动继续'),
      ]) {
        conversation.current = noSend == null
            ? MockConversation.openState
            : closed(noSend);
        await settle(tester);
        expect(find.text(text), findsOneWidget, reason: '$noSend');
        expect(find.textContaining('已暂停'), findsOneWidget);
        expect(key('message.cancelDownload'), findsOneWidget);
      }
    });

    testWidgets('of the user stop when they come back, not when they leave', (
      tester,
    ) async {
      MessageView own(String id, AttachmentState state, SendState sending) =>
          outgoing(
            id,
            '',
            content: MessageContent.file(file: AttachmentInfo(state: state)),
            sending: sending,
          );
      final conversation = _conversation([
        item(
          own(
            'leaves',
            const AttachmentState.transferring(),
            const SendState.sending(),
          ),
        ),
        item(
          own(
            'failed',
            const AttachmentState.failed(error: offline),
            const SendState.failed(error: offline),
          ),
        ),
        item(
          own('old', const AttachmentState.remote(), const SendState.sent()),
        ),
      ]);
      await pumpPage(tester, conversationPage(conversation));
      expect(key('message.cancelDownload'), findsNothing);
      expect(find.text('没有下载成功'), findsNothing);
      await _tap(tester, key('message.download'));
      await _tap(
        tester,
        find.descendant(
          of: bubble('old'),
          matching: key('message.cancelDownload'),
        ),
      );
      expect(key('message.download'), findsOneWidget);
    });

    testWidgets('an image that did not come can be tried again', (
      tester,
    ) async {
      var broken = true;
      final conversation = _conversation(
        [
          item(
            incoming(
              'image',
              '',
              content: const MessageContent.image(
                file: AttachmentInfo(state: AttachmentState.remote()),
                width: 400,
                height: 300,
              ),
            ),
          ),
        ],
        id: 'images',
        fetch: () async {
          if (broken) throw offline;
        },
      )..thumbnailBytes['image'] = demoPicture;
      await pumpPage(tester, conversationPage(conversation));
      expect(find.text('没有取到图片，点这里再试'), findsOneWidget);
      final place = tester.getRect(bubble('image'));

      broken = false;
      await tester.tap(key('message.imageRetry'));
      await tester.pump();
      await loadImages(tester);
      expect(key('message.image'), findsOneWidget);
      // The image has its place before it is there.
      expect(tester.getRect(bubble('image')), place);
    });
  });

  group('where nobody is logged in any more', () {
    late MockUsirApp core;

    setUp(() => core = appIn(SessionPhase.readOnly));

    /// What everything that has to come from elsewhere waits for.
    Future<void> comes() async {
      if (!core.phone.session.value.isLoggedIn) throw MockErrors.noSession;
    }

    Future<void> show(WidgetTester tester, MockConversation conversation) =>
        pumpPage(
          tester,
          conversationPage(conversation, channel: true),
          core: core,
        );

    Future<void> logIn(WidgetTester tester) async {
      core.phone.session.value = appIn().phone.session.value;
      await settle(tester);
    }

    /// Nothing in the messages can be tapped.
    void nothingToTap(WidgetTester tester) {
      final places = find.descendant(of: _list, matching: find.byType(InkWell));
      for (final place in tester.widgetList<InkWell>(places)) {
        expect(place.onTap, isNull);
      }
    }

    testWidgets('a file that is not here says so, until it can come', (
      tester,
    ) async {
      MessageContent voice(AttachmentState state) => MessageContent.voice(
        file: AttachmentInfo(state: state),
        waveform: Uint8List(0),
      );
      MessageContent file(AttachmentState state) =>
          MessageContent.file(file: AttachmentInfo(state: state));
      for (final (content, way, missing, gone) in [
        (file, 'message.download', '这台手机上没有这个文件', '文件已经不在了'),
        (voice, 'message.voice', '这台手机上没有这条语音', '语音已经不在了'),
      ]) {
        core = appIn(SessionPhase.readOnly);
        final conversation = _conversation([
          item(incoming('1', '', content: content(const .remote()))),
          item(
            incoming('2', '', content: content(const .failed(error: offline))),
          ),
          item(incoming('3', '', content: content(const .gone()))),
        ]);
        await show(tester, conversation);
        expect(find.text(missing), findsNWidgets(2));
        // What is gone everywhere, still is.
        expect(find.text(gone), findsOneWidget);
        nothingToTap(tester);

        await logIn(tester);
        expect(find.text(missing), findsNothing);
        expect(find.text(gone), findsOneWidget);
        await _tap(
          tester,
          find.descendant(of: bubble('1'), matching: key(way)),
        );
        expect(
          conversation.message('1')!.content,
          content(const AttachmentState.transferring()),
        );
      }
    });

    testWidgets('an image that is not here says so, until it can come', (
      tester,
    ) async {
      MessageContent image(AttachmentState state) => MessageContent.image(
        file: AttachmentInfo(state: state),
        width: 400,
        height: 300,
      );
      final conversation = _conversation(
        [
          item(incoming('1', '', content: image(const .remote()))),
          item(incoming('2', '', content: image(const .gone()))),
        ],
        id: 'elsewhere',
        fetch: comes,
      );
      conversation.thumbnailBytes.addAll({'1': demoPicture, '2': demoPicture});
      await show(tester, conversation);
      expect(find.text('这台手机上没有这张图片'), findsOneWidget);
      expect(find.text('图片已经不在了'), findsOneWidget);
      nothingToTap(tester);

      await logIn(tester);
      await loadImages(tester);
      expect(find.text('这台手机上没有这张图片'), findsNothing);
      expect(key('message.image'), findsOneWidget);
    });

    testWidgets('messages that are not here say so, until they can come', (
      tester,
    ) async {
      final all = chatter(150);
      final conversation = _conversation(
        [
          ...all.take(143),
          const TimelineItem.gap(id: 'gap', state: GapState.open()),
          ...all.skip(147),
        ],
        gaps: {'gap': all.sublist(143, 147)},
        fetch: comes,
      );
      await show(tester, conversation);
      expect(find.text('这里有一段消息不在这台手机上'), findsOneWidget);
      expect(key('gap.gap'), findsNothing);
      await logIn(tester);
      await _tap(tester, key('gap.gap'));
      expect(bubble('144'), findsOneWidget);

      core = appIn(SessionPhase.readOnly);
      await show(tester, conversation);
      await _scroll(tester, 10000);
      await _scroll(tester, 10000);
      expect(find.text('更早的消息不在这台手机上').hitTestable(), findsOneWidget);
      expect(key('timeline.older'), findsNothing);
      await logIn(tester);
      await _tap(tester, key('timeline.older'));
      await _scroll(tester, 10000);
      expect(bubble('1'), findsOneWidget);
    });

    testWidgets('so does the page when there are none at all', (tester) async {
      await show(tester, _BareConversation(MockErrors.noSession));
      expect(find.text('这台手机上没有这里的消息'), findsOneWidget);
      expect(key('page.retry'), findsNothing);
      await logIn(tester);
      expect(key('page.retry'), findsOneWidget);

      // Something else is wrong.
      core = appIn(SessionPhase.readOnly);
      await show(tester, _BareConversation(MockErrors.archiveBusy));
      expect(find.text('这台手机上没有这里的消息'), findsNothing);
      expect(key('page.retry'), findsOneWidget);
    });

    testWidgets('a suspended account still gets everything', (tester) async {
      core = appIn()..phone.suspend(MockPhone.suspension());
      await show(
        tester,
        _conversation([
          item(
            incoming(
              '1',
              '',
              content: const MessageContent.file(
                file: AttachmentInfo(state: AttachmentState.remote()),
              ),
            ),
          ),
        ]),
      );
      expect(key('message.download'), findsOneWidget);
    });
  });

  testWidgets('a backup file says what it does not have', (tester) async {
    final all = chatter(20);
    final conversation = _conversation(
      [
        ...all.take(15),
        const TimelineItem.gap(id: 'gap', state: GapState.open()),
        ...all.skip(17),
      ],
      state: closed(const NoSendReason.archive()),
      fetch: () async => throw MockErrors.unsupported,
    );
    await pumpPage(tester, conversationPage(conversation));
    expect(find.text('这里有一段消息，备份文件里没有'), findsOneWidget);
    expect(key('gap.gap'), findsNothing);
  });

  testWidgets('an image that was gone is asked for when it comes again', (
    tester,
  ) async {
    MessageContent image(AttachmentState state) => MessageContent.image(
      file: AttachmentInfo(state: state),
      width: 400,
      height: 300,
    );
    var asked = 0;
    final conversation = _conversation(
      [
        item(
          incoming('image', '', content: image(const AttachmentState.gone())),
        ),
      ],
      id: 'again',
      fetch: () async => asked++,
    );
    void becomes(AttachmentState state) => conversation.changeMessage(
      'image',
      (message) => message.copy(content: image(state)),
    );
    await pumpPage(tester, conversationPage(conversation));
    expect(find.text('图片已经不在了'), findsOneWidget);
    expect(asked, 1);

    conversation.thumbnailBytes['image'] = demoPicture;
    becomes(const AttachmentState.remote());
    await tester.pump();
    await loadImages(tester);
    expect(key('message.image'), findsOneWidget);
    expect(asked, 2);

    // Not when it only comes or goes.
    becomes(const AttachmentState.transferring());
    await tester.pump();
    becomes(const AttachmentState.gone());
    await settle(tester);
    expect(key('message.image'), findsOneWidget);
    expect(asked, 2);
  });

  testWidgets('an image that nobody vouched for goes with its message', (
    tester,
  ) async {
    MessageView image([UnprovenReason? unproven]) => incoming(
      'image',
      '',
      content: const MessageContent.image(
        file: AttachmentInfo(state: AttachmentState.local()),
        width: 400,
        height: 300,
      ),
      unproven: unproven,
    );
    const before = Color(0xffb71c1c);
    const after = Color(0xff1565c0);
    final shown = find.descendant(
      of: bubble('image'),
      matching: find.byType(RawImage),
    );
    final comes = Completer<void>();
    var asked = 0;
    final conversation = _conversation(
      [item(image(UnprovenReason.handedOver))],
      id: 'unproven',
      fetch: () async {
        if (++asked > 1) await comes.future;
      },
    );
    conversation.thumbnailBytes['image'] = await plainPicture(tester, before);
    await pumpPage(tester, conversationPage(conversation));
    await seePicture(tester, on: bubble('image'), color: before);

    // The other phone sends it once more: it takes the place of that one.
    conversation
      ..thumbnailBytes['image'] = await plainPicture(tester, after)
      ..changeMessage('image', (_) => image());
    await settle(tester);
    expect(shown, findsNothing);
    comes.complete();
    await seePicture(tester, on: bubble('image'), color: after);
    expect(asked, 2);
  });

  testWidgets('an image without a preview can be opened', (tester) async {
    const refused = [
      MockErrors.unsupported,
      MockErrors.notFound,
      MockErrors.noSession,
      notAsSent,
    ];
    for (final (index, error) in refused.indexed) {
      final conversation = _conversation(
        [
          item(
            incoming(
              'image',
              '',
              content: const MessageContent.image(
                file: AttachmentInfo(state: AttachmentState.local()),
                width: 400,
                height: 300,
              ),
            ),
          ),
        ],
        id: 'none$index',
        fetch: () async => throw error,
      );
      await pumpPage(tester, conversationPage(conversation));
      expect(find.text('没有预览，点这里打开图片'), findsOneWidget);
      await _tap(tester, key('message.imageOpen'));
      expect(find.byType(MessageImagePage), findsOneWidget);
    }

    // The same when it has come, and the phone cannot draw it.
    final conversation = _conversation([
      item(
        incoming(
          'image',
          '',
          content: const MessageContent.image(
            file: AttachmentInfo(state: AttachmentState.remote()),
          ),
        ),
      ),
    ], id: 'broken')..thumbnailBytes['image'] = Uint8List.fromList([1, 2, 3]);
    await pumpPage(tester, conversationPage(conversation));
    await tester.runAsync(() async {
      final image = tester.widget<Image>(find.byType(Image)).image;
      final context = tester.element(find.byType(Image));
      await precacheImage(image, context, onError: (_, _) {});
    });
    await tester.pump();
    expect(key('message.imageOpen'), findsOneWidget);
  });

  testWidgets('an image has a preview once all of it is here', (tester) async {
    MessageContent image(AttachmentState state) => MessageContent.image(
      file: AttachmentInfo(state: state),
      width: 400,
      height: 300,
    );
    var asked = 0;
    final conversation = _conversation(
      [
        item(
          incoming('image', '', content: image(const AttachmentState.remote())),
        ),
      ],
      id: 'bare',
      fetch: () async {
        if (++asked == 1) throw MockErrors.unsupported;
      },
    )..thumbnailBytes['image'] = demoPicture;
    void becomes(AttachmentState state) => conversation.changeMessage(
      'image',
      (message) => message.copy(content: image(state)),
    );
    await pumpPage(tester, conversationPage(conversation));
    expect(key('message.imageOpen'), findsOneWidget);
    expect(find.textContaining('没有预览'), findsOneWidget);
    // While the wheel turns, nothing stands behind it.
    becomes(const AttachmentState.transferring());
    await settle(tester);
    expect(find.byType(TransferWheel), findsOneWidget);
    expect(find.textContaining('没有预览'), findsNothing);
    expect(key('message.image'), findsOneWidget);
    expect(asked, 1);

    becomes(const AttachmentState.local());
    await tester.pump();
    await loadImages(tester);
    expect(key('message.image'), findsOneWidget);
    expect(asked, 2);
  });

  testWidgets('an image that the user is back at is asked for again', (
    tester,
  ) async {
    var asked = 0;
    final comes = Completer<void>();
    final conversation = _conversation(
      [
        ...chatter(60),
        item(
          incoming(
            'image',
            '',
            content: const MessageContent.image(
              file: AttachmentInfo(state: AttachmentState.remote()),
              width: 400,
              height: 300,
            ),
          ),
        ),
      ],
      id: 'waits',
      fetch: () {
        asked++;
        return comes.future;
      },
    )..thumbnailBytes['image'] = demoPicture;
    await pumpPage(tester, conversationPage(conversation));
    expect(asked, 1);
    await tester.drag(find.byType(ConversationView), const Offset(0, 6000));
    await settle(tester);
    expect(bubble('image'), findsNothing);
    await _tap(tester, key('conversation.toEnd'));
    await settle(tester);
    expect(bubble('image'), findsOneWidget);
    expect(asked, 2);

    comes.complete();
    await loadImages(tester);
    expect(key('message.image'), findsOneWidget);
    // It is here now, and stays.
    await tester.drag(find.byType(ConversationView), const Offset(0, 6000));
    await settle(tester);
    await _tap(tester, key('conversation.toEnd'));
    await settle(tester);
    expect(key('message.image'), findsOneWidget);
    expect(asked, 2);
  });

  group('opening', () {
    testWidgets('can be tried again', (tester) async {
      var broken = true;
      final conversation = _conversation(chatter(2));
      await pumpPage(
        tester,
        Scaffold(
          body: ConversationView(
            id: 'chat',
            open: (_) async => broken ? throw offline : conversation,
          ),
        ),
      );
      expect(find.text('连不上服务器。请检查网络，再试一次。'), findsOneWidget);

      broken = false;
      await _tap(tester, key('page.retry'));
      expect(bubble('2'), findsOneWidget);
    });

    testWidgets('that comes too late leaves nothing behind', (tester) async {
      final conversation = _conversation(chatter(2));
      final opened = Completer<Conversation>();
      await pumpPage(
        tester,
        Scaffold(
          body: ConversationView(id: 'chat', open: (_) => opened.future),
        ),
      );
      tester.state<NavigatorState>(find.byType(Navigator).first).pop();
      await settle(tester);
      opened.complete(conversation);
      await settle(tester);

      expect(conversation.isDisposed, isTrue);
    });
  });
}
