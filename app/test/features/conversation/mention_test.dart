// SPDX-License-Identifier: AGPL-3.0-only

// Mentioning members of a channel, and all of them.
@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/mentioning.dart';
import 'package:usir_app/shell/navigation.dart';

import 'conversations.dart';

final _field = find.byType(TextField);

const _toAda = MentionTarget.member(memberId: 'ada');

/// What the page for choosing was asked.
List<bool> _asked = [];

/// Stands for the page where the user chooses somebody.
Future<Mentioned?> _whom(BuildContext context, {required bool everyone}) {
  _asked.add(everyone);
  return openPage<Mentioned>(
    context,
    Builder(
      builder: (context) => UsirPage(
        title: '选人',
        children: [
          UsirButton(
            key: const Key('choice'),
            label: 'Ada',
            onPressed: () =>
                closePage<Mentioned>(context, (target: _toAda, name: 'Ada')),
          ),
        ],
      ),
    ),
  );
}

/// The state of a channel in which the user can write.
ConversationState _writable({bool everyone = false, bool encrypted = false}) =>
    ConversationState(
      unread: 0,
      unreadMentions: 0,
      mute: MuteState(muted: false, mentions: encrypted ? null : true),
      mayMentionEveryone: everyone,
      otherAccounts: const [],
    );

SendingConversation _channel({
  List<TimelineItem>? items,
  ConversationState? state,
}) => SendingConversation(
  items: items ?? chatter(5),
  state: state ?? _writable(),
);

Widget _page(MockConversation conversation, {bool offersEveryone = false}) =>
    conversationPage(
      conversation,
      channel: true,
      whom: _whom,
      offersEveryone: offersEveryone,
    );

Future<SendingConversation> _open(
  WidgetTester tester, {
  List<TimelineItem>? items,
  ConversationState? state,
  bool offersEveryone = false,
}) async {
  final conversation = _channel(items: items, state: state);
  await pumpPage(tester, _page(conversation, offersEveryone: offersEveryone));
  return conversation;
}

MentioningController _written(WidgetTester tester) =>
    tester.widget<TextField>(_field).controller! as MentioningController;

/// The mention of [target] that begins at [start] and calls it [name].
Mention _mention(String name, MentionTarget target, {int start = 0}) =>
    Mention(start: start, end: start + name.length, target: target);

/// The text that went out last, and whom it mentions.
(String, List<Mention>) _lastText(SendingConversation conversation) =>
    switch (conversation.sent.last.content) {
      NewContent_Text(:final text, :final mentions) => (text, mentions),
      final other => throw StateError('$other'),
    };

Future<void> _longPress(WidgetTester tester, Finder target) async {
  await tester.longPress(target);
  await settle(tester);
}

/// The last picture beside a message of [memberId].
Finder _picture(String memberId) => key('sender.$memberId').last;

void main() {
  setUpGoldens();

  setUp(() => _asked = []);

  pageGolden(
    'mention_written',
    page: () => _page(_channel()),
    act: (tester) async {
      await typeInto(tester, _field, '@');
      await tapOn(tester, key('choice'));
      await typeInto(tester, _field, '@Ada 明天早上几点出发？');
    },
  );

  pageGolden(
    'mention_everyone',
    page: () => _page(
      _channel(state: _writable(everyone: true, encrypted: true)),
      offersEveryone: true,
    ),
    act: (tester) async {
      await typeInto(tester, _field, '周六的活动改到周日。');
      await tapOn(tester, key('input.everyone'));
    },
  );

  group('An @', () {
    testWidgets('asks whom to mention', (tester) async {
      final conversation = await _open(tester);
      await typeInto(tester, _field, '早 @');
      expect(find.text('选人'), findsOne);
      expect(_asked, [false]);

      await tapOn(tester, key('choice'));
      expect(_written(tester).text, '早 @Ada ');
      expect(_written(tester).selection.baseOffset, 7);
      // The user can go on writing at once.
      expect(tester.testTextInput.isVisible, isTrue);

      await tapOn(tester, key('input.send'));
      final mention = _mention('@Ada', _toAda, start: 2);
      final (text, mentions) = _lastText(conversation);
      expect(text, '早 @Ada ');
      expect(mentions, [mention]);
      expect(_written(tester).text, isEmpty);
      expect(_written(tester).mentions, isEmpty);
      // Others see who is mentioned.
      final TimelineItem_Message(:message) =
          conversation.items.last as TimelineItem_Message;
      final content = message.content as MessageContent_Text;
      expect(content.text, '早 @Ada');
      expect(content.mentions, [mention]);
    });

    testWidgets('stays when the user chooses nobody', (tester) async {
      final conversation = await _open(tester);
      await typeInto(tester, _field, '@');
      await goBack(tester);
      expect(_written(tester).text, '@');
      expect(tester.testTextInput.isVisible, isTrue);
      expect(_asked, hasLength(1));

      await typeInto(tester, _field, '@ 7 点');
      expect(_asked, hasLength(1));
      await tapOn(tester, key('input.send'));
      expect(_lastText(conversation).$2, isEmpty);
    });

    testWidgets('in a mail address asks for nothing', (tester) async {
      await _open(tester);
      await typeInto(tester, _field, 'mail to ada@');
      await typeInto(tester, _field, 'mail to ada@usir.test');
      expect(_asked, isEmpty);
    });

    testWidgets('is only text in a private chat', (tester) async {
      final conversation = SendingConversation(items: chatter(5));
      await pumpPage(tester, conversationPage(conversation));
      await typeInto(tester, _field, '@');
      expect(find.text('选人'), findsNothing);
      expect(_written(tester).text, '@');
    });

    testWidgets('does not take a name once the user cannot write', (
      tester,
    ) async {
      final conversation = await _open(tester);
      await typeInto(tester, _field, '@');
      conversation.current = closed(const NoSendReason.mutedAll());
      await settle(tester);
      await tapOn(tester, key('choice'));
      expect(_field, findsNothing);
      expect(tester.takeException(), isNull);
      expect((await conversation.draft())?.text, '@');
    });

    testWidgets('says whether everyone can be chosen', (tester) async {
      await _open(tester, state: _writable(everyone: true));
      await typeInto(tester, _field, '@');
      expect(_asked, [true]);
    });
  });

  group('A mention', () {
    testWidgets('goes as a whole, and the keyboard hears of it', (
      tester,
    ) async {
      await _open(tester);
      await typeInto(tester, _field, '@');
      await tapOn(tester, key('choice'));

      // Two taps on the key that deletes.
      for (final text in ['@Ada', '@Ad']) {
        tester.testTextInput.updateEditingValue(
          TextEditingValue(
            text: text,
            selection: TextSelection.collapsed(offset: text.length),
          ),
        );
        await tester.pump();
      }
      expect(_written(tester).text, isEmpty);
      expect(tester.testTextInput.editingState?['text'], isEmpty);
      expect(key('input.attach'), findsOne);
    });

    testWidgets('goes as a whole with the key beside the emoji', (
      tester,
    ) async {
      await _open(tester);
      await typeInto(tester, _field, '早@');
      await tapOn(tester, key('choice'));
      await tapOn(tester, key('input.emoji'));
      await tapOn(tester, key('emoji.delete'));
      expect(_written(tester).text, '早@Ada');
      await tapOn(tester, key('emoji.delete'));
      expect(_written(tester).text, '早');
    });

    testWidgets('stays in the draft', (tester) async {
      final conversation = await _open(tester);
      await typeInto(tester, _field, '问 @');
      await tapOn(tester, key('choice'));
      await goBack(tester);
      final draft = await conversation.draft();
      expect(draft?.text, '问 @Ada ');
      expect(draft?.mentions, [_mention('@Ada', _toAda, start: 2)]);

      await pumpPage(tester, _page(conversation));
      expect(_written(tester).text, '问 @Ada ');
      await tapOn(tester, key('input.send'));
      expect(_lastText(conversation).$2, [_mention('@Ada', _toAda, start: 2)]);
      expect(await conversation.draft(), isNull);
    });

    testWidgets('comes back with a text that did not go', (tester) async {
      final conversation = await _open(tester);
      await typeInto(tester, _field, '@');
      await tapOn(tester, key('choice'));
      conversation.taking = Completer();
      await tapOn(tester, key('input.send'));
      expect(_written(tester).text, isEmpty);
      await typeInto(tester, _field, '还有');
      conversation.taking!.completeError(offline);
      await settle(tester);
      expect(_written(tester).text, '@Ada \n还有');

      conversation.taking = null;
      await tapOn(tester, key('input.send'));
      expect(_lastText(conversation).$2, [_mention('@Ada', _toAda)]);
    });

    testWidgets('is one of fifty at most', (tester) async {
      final conversation = await _open(tester);
      final text = _written(tester);
      for (var number = 1; number <= 52; number++) {
        text.mention((
          target: MentionTarget.member(memberId: '$number'),
          name: '$number',
        ));
      }
      // The same one again does not count.
      text.mention((
        target: const MentionTarget.member(memberId: '1'),
        name: '1',
      ));
      await settle(tester);
      expect(find.text('最多提醒 50 个人，现在多了 2 个。'), findsOne);
      await tapOn(tester, key('input.send'));
      expect(conversation.sent, isEmpty);

      text
        ..forget(const MentionTarget.member(memberId: '51'))
        ..forget(const MentionTarget.member(memberId: '52'));
      await settle(tester);
      expect(key('input.tooMany'), findsNothing);
      await tapOn(tester, key('input.send'));
      expect(_lastText(conversation).$2, hasLength(51));
    });
  });

  group('A long press on the picture beside a message', () {
    testWidgets('mentions who sent it', (tester) async {
      await _open(
        tester,
        items: [
          item(incoming('1', 'hello')),
          item(incoming('2', '在吗', sender: ben)),
        ],
      );
      await typeInto(tester, _field, '你好');
      await _longPress(tester, _picture('ben'));
      expect(_written(tester).text, '你好@小本 ');
      expect(_written(tester).mentions, [
        _mention('@小本', const MentionTarget.member(memberId: 'ben'), start: 2),
      ]);
      expect(tester.testTextInput.isVisible, isTrue);

      // A tap still opens the page about them, and a second name follows.
      await _longPress(tester, _picture('ada'));
      expect(_written(tester).text, '你好@小本 @Ada ');
    });

    testWidgets('has the field back in place of the bar for speaking', (
      tester,
    ) async {
      await _open(tester);
      await tapOn(tester, key('input.voice'));
      expect(_field, findsNothing);
      await _longPress(tester, _picture('ada'));
      expect(_written(tester).text, '@Ada ');
      expect(tester.testTextInput.isVisible, isTrue);
    });

    testWidgets('is offered by screen readers', (tester) async {
      final semantics = tester.ensureSemantics();
      await _open(tester);
      final picture = tester.getSemantics(_picture('ada'));
      expect(
        picture,
        isSemantics(
          label: 'Ada 的资料',
          isButton: true,
          hasTapAction: true,
          hasLongPressAction: true,
          onLongPressHint: '提醒这个人',
        ),
      );
      tester.binding.performSemanticsAction(
        SemanticsActionEvent(
          type: SemanticsAction.longPress,
          viewId: tester.view.viewId,
          nodeId: picture.id,
        ),
      );
      await settle(tester);
      expect(_written(tester).text, '@Ada ');
      semantics.dispose();
    });

    testWidgets('does nothing for one who has left', (tester) async {
      const gone = MessageSender(memberId: 'gone', name: 'Gus');
      await _open(tester, items: [item(incoming('1', 'bye', sender: gone))]);
      await _longPress(tester, _picture('gone'));
      expect(_written(tester).text, isEmpty);
    });

    testWidgets('does nothing where the user cannot write', (tester) async {
      final semantics = tester.ensureSemantics();
      final conversation = await _open(
        tester,
        state: closed(const NoSendReason.mutedAll()),
      );
      await _longPress(tester, _picture('ada'));
      expect(
        tester.getSemantics(_picture('ada')),
        isSemantics(hasTapAction: true, hasLongPressAction: false),
      );
      conversation.current = _writable();
      await settle(tester);
      expect(_written(tester).text, isEmpty);
      await _longPress(tester, _picture('ada'));
      expect(_written(tester).text, '@Ada ');
      semantics.dispose();
    });
  });

  group('The tick for everyone', () {
    final tick = key('input.everyone');
    const everyone = MentionTarget.everyone();

    bool ticked(WidgetTester tester) => tester.widget<CheckRow>(tick).value;

    Future<SendingConversation> announce(
      WidgetTester tester, {
      bool encrypted = false,
    }) => _open(
      tester,
      state: _writable(everyone: true, encrypted: encrypted),
      offersEveryone: true,
    );

    testWidgets('mentions everyone at the beginning', (tester) async {
      final conversation = await announce(tester);
      expect(ticked(tester), isFalse);
      await typeInto(tester, _field, '明天休息');
      await tapOn(tester, tick);
      expect(ticked(tester), isTrue);
      expect(_written(tester).text, '@所有人 明天休息');
      // Who has muted an open community still hears of it.
      expect(find.textContaining('免打扰'), findsNothing);

      await tapOn(tester, key('input.send'));
      final (text, mentions) = _lastText(conversation);
      expect(text, '@所有人 明天休息');
      expect(mentions, [_mention('@所有人', everyone)]);
      expect(ticked(tester), isFalse);
    });

    testWidgets('takes it out again', (tester) async {
      await announce(tester);
      await typeInto(tester, _field, '明天休息');
      await tapOn(tester, tick);
      await tapOn(tester, tick);
      expect(ticked(tester), isFalse);
      expect(_written(tester).text, '明天休息');
    });

    testWidgets('follows what the user does with the text', (tester) async {
      await announce(tester);
      await tapOn(tester, tick);
      expect(_written(tester).text, '@所有人 ');
      await typeInto(tester, _field, '');
      expect(ticked(tester), isFalse);
      // Only a mention tells anybody.
      await typeInto(tester, _field, '@所有人 明天休息');
      expect(ticked(tester), isFalse);
    });

    testWidgets('says who does not hear of it in an encrypted community', (
      tester,
    ) async {
      await announce(tester, encrypted: true);
      expect(find.textContaining('免打扰'), findsNothing);
      await tapOn(tester, tick);
      expect(find.text('社群端到端加密，设了免打扰的人不会收到提醒。'), findsOne);
    });

    testWidgets('is not there while the user speaks', (tester) async {
      await announce(tester);
      await tapOn(tester, key('input.voice'));
      expect(tick, findsNothing);
      await tapOn(tester, key('input.voice'));
      expect(tick, findsOne);
    });

    testWidgets('is only for those who may, and only for announcements', (
      tester,
    ) async {
      final conversation = await _open(tester, offersEveryone: true);
      expect(tick, findsNothing);
      conversation.current = _writable(everyone: true);
      await settle(tester);
      expect(tick, findsOne);

      await _open(tester, state: _writable(everyone: true));
      expect(tick, findsNothing);
    });
  });
}
