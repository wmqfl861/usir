// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "make room on the phone", run against the mock core (test/)
// and on the phones on the real one with real servers (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/core_harness.dart';

/// Clears the pictures of people and communities that the phone keeps, and the
/// pictures and files of [communities], each in one of its channels. Nowhere
/// else are there any. Begins and ends on the tabs.
Future<void> makeRoom(
  WidgetTester tester, {
  required List<String> communities,
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('tab.me');
  await scrollTo(tester, find.byKey(const Key('me.storage')));
  await tap('me.storage');
  await tap('storage.clearCache');
  await pumpUntilFound(tester, find.text('缓存清掉了'));

  for (final community in communities) {
    await tapWhenFound(tester, find.widgetWithText(SectionRow, community));
    await tap('clear.go');
    await tap('dialog.confirm');
  }
  // The page counts again.
  await pumpUntilFound(tester, find.text('哪个聊天里都没有图片、视频和文件。'));
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
}
