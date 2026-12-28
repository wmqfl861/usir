// SPDX-License-Identifier: AGPL-3.0-only

// What people do with messages in the conversation that is open, one step of
// one of them at a time: write one, find what somebody else wrote, answer it,
// take one back, begin to report one (the rest is in reports.dart). Private
// chats and channels have the same page. Run against the mock core (test/) and
// by two people on two real servers (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/features/conversation/message_text.dart';

import '../support/core_harness.dart';

/// Writes [text] and sends it.
Future<void> writeMessage(WidgetTester tester, String text) async {
  await typeWhenFound(tester, find.byType(TextField), text);
  await _tap(tester, 'input.send');
  await findMessage(tester, text);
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

/// Finds the message that says [text].
Future<void> findMessage(WidgetTester tester, String text) async {
  await pumpUntilFound(tester, _bubble(text));
  await tester.pumpAndSettle();
  expect(_bubble(text), findsOneWidget);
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
  // All of its row takes the tap there.
  await tester.tapAt(tester.getCenter(_bubble(text)));
  await tester.pumpAndSettle();
}

/// The message that says [text], and no answer that quotes it.
Finder _bubble(String text) => find.ancestor(
  of: find.byWidgetPredicate(
    (widget) => widget is MessageText && widget.text == text,
  ),
  matching: find.byWidgetPredicate(
    (widget) => switch (widget.key) {
      ValueKey<String>(:final value) => value.startsWith('bubble.'),
      _ => false,
    },
  ),
);

/// Opens the menu of the message [text] and takes what has [icon].
Future<void> _choose(WidgetTester tester, String text, IconData icon) async {
  await findMessage(tester, text);
  await tester.longPress(_bubble(text));
  await tapWhenFound(tester, find.byIcon(icon));
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, String key) =>
    tapWhenFound(tester, find.byKey(Key(key)));
