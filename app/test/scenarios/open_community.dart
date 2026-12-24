// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "make a community that anybody can join, hand on its link and
// join with it", run against the mock core (test/) and by two people on two
// real servers (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';

Future<void> _tap(WidgetTester tester, String key) =>
    tapWhenFound(tester, find.byKey(Key(key)));

/// Taps what is at the end of a long page, which builds it only once that
/// comes near; [on] is a text at its beginning.
Future<void> _tapFurtherDown(
  WidgetTester tester,
  String key, {
  required String on,
}) async {
  await pumpUntilFound(tester, find.text(on));
  await scrollTo(tester, find.byKey(Key(key)));
  await _tap(tester, key);
}

/// Makes a community that anybody can join, from the tabs on, and ends up in
/// it.
Future<void> makeOpenCommunity(
  WidgetTester tester, {
  required String name,
}) async {
  await _tap(tester, 'tab.communities');
  await _tap(tester, 'communities.create');
  await typeWhenFound(tester, find.byKey(const Key('create.name')), name);
  await _tap(tester, 'create.next');
  await _tap(tester, 'create.mode.open');
  await _tap(tester, 'create.next');
  await _tapFurtherDown(tester, 'create.now', on: '聊天消息保留多久？');
  await _isInside(tester, name);
}

/// Puts the link of the community that is open on the clipboard, and goes
/// back to the community.
Future<void> copyCommunityLink(WidgetTester tester) async {
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.code');
  await _tapFurtherDown(tester, 'community.copyLink', on: '社群的二维码');
  for (var page = 0; page < 2; page++) {
    await tapWhenFound(tester, find.byType(BackButton));
  }
  await pumpUntilFound(tester, find.byKey(const Key('channels.profile')));
}

/// Opens the community of the link on the clipboard, from the tabs on, and
/// joins it: anybody can. The app asks before it gets in touch with a server
/// that is not the one of the account ([asksFirst]).
Future<void> joinByLink(
  WidgetTester tester, {
  required String name,
  required bool asksFirst,
}) async {
  await _tap(tester, 'tab.communities');
  await _tap(tester, 'scan.open');
  await _tap(tester, 'scan.paste');
  if (asksFirst) {
    await pumpUntilFound(tester, find.byKey(const Key('preview.goOn')));
    expect(find.text(name), findsNothing);
    await _tap(tester, 'preview.goOn');
  }
  await pumpUntilFound(tester, find.byKey(const Key('preview.enter')));
  expect(find.text(name), findsOneWidget);
  expect(find.textContaining(_notEncrypted), findsOneWidget);
  await _tap(tester, 'preview.enter');
  await _isInside(tester, name);
}

const _notEncrypted = '任何人可加入，内容不加密';

Future<void> _isInside(WidgetTester tester, String name) async {
  await pumpUntilFound(tester, find.byKey(const Key('channels.profile')));
  await tester.pumpAndSettle();
  expect(find.text(name), findsOneWidget);
  expect(find.textContaining(_notEncrypted), findsOneWidget);
}
