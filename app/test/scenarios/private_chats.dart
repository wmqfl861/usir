// SPDX-License-Identifier: AGPL-3.0-only

// How two people come to a private chat, one step of one of them at a time:
// hand on the account ID or the link, ask with it, take the request back,
// accept one, and then decide how the messages travel. Run against the mock core (test/) and
// by two people on two real servers (integration_test/). What they write there
// is in messages.dart.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';

/// Puts the ID of the account on the clipboard, from the tabs on, and goes
/// back to them.
Future<void> copyAccountId(WidgetTester tester) async {
  await _tap(tester, 'tab.me');
  await _tap(tester, 'me.profile');
  await _tap(tester, 'profile.id');
  await _back(tester);
}

/// Puts the link of the account on the clipboard, from the tabs on, and goes
/// back to them.
Future<void> copyAccountLink(WidgetTester tester) async {
  await _tap(tester, 'tab.me');
  await _tap(tester, 'me.code');
  await _tap(tester, 'code.copy');
  await _back(tester);
}

/// Asks the account on the clipboard for a private chat, from the tabs on, and
/// goes back to them. A user whose account has no name yet takes [name]
/// before. With a link of somebody on another server ([byLink]) the app asks
/// before it gets in touch with that, and then says who it is.
Future<void> askForChat(
  WidgetTester tester, {
  String? name,
  required String note,
  bool byLink = false,
}) async {
  await _tap(tester, 'tab.messages');
  await _tap(tester, 'messages.start');
  await _tap(tester, 'start.paste');
  await _tap(tester, 'start.next');
  if (byLink) {
    await _tap(tester, 'person.goOn');
    await pumpUntilFound(tester, find.text('没有发现问题'));
    await _tap(tester, 'person.chat');
  }
  if (name != null) {
    await _tap(tester, 'nameless.choose');
    await _type(tester, 'name.field', name);
    await _tap(tester, 'name.save');
  }
  await _type(tester, 'compose.note', note);
  expect(find.byKey(const Key('nameless')), findsNothing);
  await _tap(tester, 'compose.send');
  await pumpUntilFound(tester, find.byKey(const Key('chat.withdraw')));
  await tester.pumpAndSettle();
  expect(find.text(note), findsOneWidget);
  await _back(tester);
}

/// Takes back the request of the user, whose only chat it is, from the tabs
/// on, and ends up there.
Future<void> takeRequestBack(WidgetTester tester) async {
  await _openChat(tester);
  await _tap(tester, 'chat.withdraw');
  await _tap(tester, 'dialog.confirm');
  await findNoChat(tester);
}

/// Finds that there is no chat, and that nobody asks for one (any more), from
/// the tabs on.
Future<void> findNoChat(WidgetTester tester) async {
  await _tap(tester, 'tab.messages');
  await pumpUntilFound(tester, find.byKey(const Key('messages.startFirst')));
}

/// Finds the only request for a chat, which is from [name] and says [note],
/// from the tabs on, and goes back to them.
Future<void> findRequest(
  WidgetTester tester, {
  required String name,
  required String note,
}) async {
  await _openRequest(tester, name, note);
  await _back(tester);
  await _back(tester);
}

/// Accepts the only request for a chat, which is from [name] and says [note],
/// from the tabs on, and ends up in the chat.
Future<void> acceptRequest(
  WidgetTester tester, {
  required String name,
  required String note,
}) async {
  await _openRequest(tester, name, note);
  await _tap(tester, 'request.accept');
  await pumpUntilFound(tester, find.byKey(const Key('chat.info')));
  await tester.pumpAndSettle();
  expect(find.text(name), findsWidgets);
}

/// Opens the only chat, from the tabs on, in which the user can write: the
/// peer has accepted.
Future<void> enterChat(WidgetTester tester) async {
  await _openChat(tester);
  await pumpUntilFound(tester, find.byType(TextField));
  // Until the page has slid in, its messages do not take a long press.
  await tester.pumpAndSettle();
}

/// Hides the address of this phone from the peer of the chat that is open, so
/// that their messages go through a relay.
Future<void> hideAddress(WidgetTester tester) async {
  await _tap(tester, 'chat.info');
  await tester.pumpAndSettle();
  final setting = find.byKey(const Key('info.hideIp'));
  await scrollTo(tester, setting);
  await tapWhenFound(tester, setting);
  await tapWhenFound(tester, find.text('开'));
  await pumpUntilFound(
    tester,
    find.descendant(of: setting, matching: find.text('开')),
  );
  await _back(tester);
}

Future<void> _openChat(WidgetTester tester) async {
  await _tap(tester, 'tab.messages');
  await tapWhenFound(tester, _starting('chat.'));
}

Future<void> _openRequest(WidgetTester tester, String name, String note) async {
  await _tap(tester, 'tab.messages');
  await _tap(tester, 'messages.notices');
  await tapWhenFound(tester, _starting('notice.'));
  await pumpUntilFound(tester, find.byKey(const Key('request.accept')));
  await tester.pumpAndSettle();
  expect(find.text(name), findsOneWidget);
  expect(find.text(note), findsOneWidget);
}

Finder _starting(String text) => find.byWidgetPredicate(
  (widget) => switch (widget.key) {
    ValueKey<String>(:final value) => value.startsWith(text),
    _ => false,
  },
);

Future<void> _tap(WidgetTester tester, String key) =>
    tapWhenFound(tester, find.byKey(Key(key)));

/// Types [text] and closes the keyboard: that of a slow phone may come up any
/// time later, and takes away the room for what is at the end of the page.
Future<void> _type(WidgetTester tester, String key, String text) async {
  await typeWhenFound(tester, find.byKey(Key(key)), text);
  FocusManager.instance.primaryFocus?.unfocus();
  await tester.pump();
}

Future<void> _back(WidgetTester tester) async {
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
}
