// SPDX-License-Identifier: AGPL-3.0-only

// What people do with messages in the conversation that is open, one step of
// one of them at a time: write one, mention somebody, send a picture, find what
// somebody else sent, answer it, keep it, send it on, take one back, begin to
// report one (the rest is in reports.dart). Private chats and channels have the
// same page. Run against the mock core (test/) and by two people on two real
// servers (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/features/communities/mention_page.dart';
import 'package:usir_app/features/conversation/message_files.dart';
import 'package:usir_app/features/conversation/message_text.dart';
import 'package:usir_app/features/messages/forward_page.dart';

import '../support/core_harness.dart';
import '../support/pictures.dart';

/// Writes [text] and sends it.
Future<void> writeMessage(WidgetTester tester, String text) async {
  await typeWhenFound(tester, find.byType(TextField), text);
  await _tap(tester, 'input.send');
  await findMessage(tester, text);
}

/// Writes a message that mentions the member [nickname] of the community and
/// then says [text], and gives all of it.
Future<String> mentionMember(
  WidgetTester tester, {
  required String nickname,
  required String text,
}) async {
  // This opens the page where the user chooses whom.
  await typeWhenFound(tester, find.byType(TextField), '@');
  await tapWhenFound(
    tester,
    find.descendant(
      of: find.byType(MentionPage),
      matching: find.text(nickname),
    ),
  );
  final mention = '@$nickname ';
  await pumpUntilFound(tester, find.widgetWithText(TextField, mention));
  await writeMessage(tester, '$mention$text');
  return '$mention$text';
}

/// Sends the picture that the user chooses on their phone, and waits until the
/// line below it says all of [marks]: how far it is, and in a private chat also
/// how it travelled.
Future<void> sendPicture(
  WidgetTester tester, {
  List<String> marks = const ['已发出'],
}) async {
  await _tap(tester, 'input.attach');
  await _tap(tester, 'attach.pictures');
  await _tap(tester, 'pictures.send');
  for (final mark in marks) {
    // The core library makes it smaller first, which takes a slow phone long.
    await pumpUntilFound(
      tester,
      find.descendant(of: _picture, matching: find.text(mark)),
      attempts: _forLong,
    );
  }
}

/// Writes one of [texts] after the other until one takes [path], and gives
/// that one. A message waits only a few seconds for two phones that have just
/// begun to connect, and goes through the server then; one of the next finds
/// them connected.
Future<String> writeMessageBy(
  WidgetTester tester, {
  required MessagePath path,
  required List<String> texts,
}) async {
  for (final text in texts) {
    await writeMessage(tester, text);
    Finder took(bool Function(String key) which) => find.descendant(
      of: _bubble(text),
      matching: find.byWidgetPredicate(
        (widget) => switch (widget.key) {
          ValueKey<String>(:final value) => which(value),
          _ => false,
        },
      ),
    );
    await pumpUntilFound(tester, took((key) => key.startsWith('path.')));
    if (took((key) => key == 'path.${path.name}').evaluate().isNotEmpty) {
      return text;
    }
  }
  fail('none of the messages took the path ${path.name}');
}

/// Finds the message that says [text]. In a channel the name of who sent it,
/// [from], is above it.
Future<void> findMessage(
  WidgetTester tester,
  String text, {
  String? from,
}) async {
  await pumpUntilFound(tester, _bubble(text));
  await tester.pumpAndSettle();
  expect(_bubble(text), findsOneWidget);
  if (from != null) expect(_nameAbove(_bubble(text), from), findsOneWidget);
}

/// Finds the message [text], in which the name of the user stands out: their
/// [nickname] in the community.
Future<void> findMention(
  WidgetTester tester,
  String text, {
  required String nickname,
}) async {
  await findMessage(tester, text);
  final MessageText(:mentions) = tester.widget(_says(text));
  expect(
    [for (final Mention(:start, :end) in mentions) text.substring(start, end)],
    ['@$nickname'],
  );
}

/// Finds the only picture that is there, which has this [color] in its middle
/// and in a channel is from [from].
Future<void> findPicture(
  WidgetTester tester, {
  String? from,
  required Color color,
}) async {
  await pumpUntilFound(tester, _picture, attempts: _forLong);
  await seePicture(tester, on: _picture, color: color);
  if (from != null) expect(_nameAbove(_picture, from), findsOneWidget);
}

/// Opens the only picture that is there, all of which comes only now, and adds
/// it to the photos of the user. Goes back to the conversation.
Future<void> keepPicture(WidgetTester tester) async {
  await _tap(tester, 'message.image');
  await pumpUntilFound(
    tester,
    find.byKey(const Key('image.whole')),
    attempts: _forLong,
  );
  await _tap(tester, 'image.save');
  await pumpUntilFound(tester, find.text('已经存进相册'));
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
}

/// Sends the only picture that is there on to the channel with the key
/// [channel] of the community [community].
Future<void> forwardPicture(
  WidgetTester tester, {
  required String community,
  required String channel,
}) async {
  await _chooseFor(tester, _picture, Icons.shortcut);
  await tapWhenFound(
    tester,
    find.descendant(
      of: find.byType(ForwardPage),
      matching: find.text(community),
    ),
  );
  await _tap(tester, 'forward.channel.$channel');
  await _tap(tester, 'forward.send');
  await pumpUntilFound(tester, find.text('已转发'));
  await tester.pumpAndSettle();
}

/// Waits until the line below the message [text] says all of [marks], such as
/// how it travelled and how far it is.
Future<void> findMarks(
  WidgetTester tester,
  String text,
  List<String> marks,
) async {
  for (final mark in marks) {
    await pumpUntilFound(
      tester,
      find.descendant(of: _bubble(text), matching: find.text(mark)),
    );
  }
}

/// Answers the message [to] with [text].
Future<void> answerMessage(
  WidgetTester tester, {
  required String to,
  required String text,
}) async {
  await _choose(tester, to, Icons.format_quote);
  await writeMessage(tester, text);
  await findAnswer(tester, to: to, text: text);
}

/// Finds the message [text] as an answer that quotes [to].
Future<void> findAnswer(
  WidgetTester tester, {
  required String to,
  required String text,
}) async {
  final quote = find.descendant(
    of: _bubble(text),
    matching: find.byKey(const Key('message.quote')),
  );
  await pumpUntilFound(
    tester,
    find.descendant(of: quote, matching: find.text(to)),
  );
}

/// Takes the message [text] of the user back.
Future<void> takeMessageBack(WidgetTester tester, String text) async {
  await _choose(tester, text, Icons.undo);
  await _tap(tester, 'dialog.confirm');
  await findTakenBack(tester, line: '你撤回了一条消息');
  expect(_bubble(text), findsNothing);
}

/// Takes the only picture there, which the user has sent, back.
Future<void> takePictureBack(WidgetTester tester) async {
  await pumpUntilFound(tester, _picture);
  await _chooseFor(tester, _picture, Icons.undo);
  await _tap(tester, 'dialog.confirm');
  await findTakenBack(tester, line: '你撤回了一条消息');
  expect(_picture, findsNothing);
}

/// Deletes the only picture there, which somebody else has sent, for everybody:
/// the user is the owner or an admin of the community.
Future<void> deletePicture(WidgetTester tester) async {
  await _chooseFor(tester, _picture, Icons.delete_outline);
  await _tap(tester, 'dialog.confirm');
  await findTakenBack(tester, line: '管理员删除了一条消息');
  expect(_picture, findsNothing);
}

/// Finds the [line] that stands in the place of a message that was taken back.
Future<void> findTakenBack(WidgetTester tester, {required String line}) async {
  await pumpUntilFound(tester, find.text(line));
  await tester.pumpAndSettle();
}

/// Begins to report the message [text] of somebody else.
Future<void> startToReport(WidgetTester tester, String text) =>
    _choose(tester, text, Icons.flag_outlined);

/// Picks the message [text] in the conversation that is open for that.
Future<void> pickMessage(WidgetTester tester, String text) async {
  await findMessage(tester, text);
  await _pick(tester, _bubble(text));
}

/// Picks the only picture there.
Future<void> pickPicture(WidgetTester tester) async {
  await pumpUntilFound(tester, _picture);
  await _pick(tester, _picture);
}

Future<void> _pick(WidgetTester tester, Finder bubble) async {
  // Its page may still be on its way: on an iPhone it comes in from the side.
  await tester.pumpAndSettle();
  // All of its row takes the tap there.
  await tester.tapAt(tester.getCenter(bubble));
  await tester.pumpAndSettle();
}

/// The message that says [text], and no answer that quotes it.
Finder _bubble(String text) => _around(_says(text));

/// What it says there.
Finder _says(String text) => find.byWidgetPredicate(
  (widget) => widget is MessageText && widget.text == text,
);

/// The message with a picture.
final _picture = _around(find.byType(MessageImage));

/// The message that has [content] in it.
Finder _around(Finder content) => find.ancestor(
  of: content,
  matching: find.byWidgetPredicate(
    (widget) => switch (widget.key) {
      ValueKey<String>(:final value) => value.startsWith('bubble.'),
      _ => false,
    },
  ),
);

/// [name] above [message], the first one of its sender there.
Finder _nameAbove(Finder message, String name) => find.descendant(
  of: find.ancestor(of: message, matching: find.byType(Column)).first,
  matching: find.text(name),
);

/// How often to look for what a slow phone needs a minute for.
const _forLong = 3000;

/// Opens the menu of the message [text] and takes what has [icon].
Future<void> _choose(WidgetTester tester, String text, IconData icon) async {
  await findMessage(tester, text);
  await _chooseFor(tester, _bubble(text), icon);
}

/// The same for the message [bubble].
Future<void> _chooseFor(
  WidgetTester tester,
  Finder bubble,
  IconData icon,
) async {
  await tester.longPress(bubble);
  await tapWhenFound(tester, find.byIcon(icon));
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, String key) =>
    tapWhenFound(tester, find.byKey(Key(key)));
