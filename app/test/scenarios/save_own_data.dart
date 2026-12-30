// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "keep a copy of what the server has about oneself", run against
// the mock core (test/) and on the phones, on the real core with a real server
// (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../support/core_harness.dart';

/// Has the server's copy of what it has about the account that the shell shows
/// saved as a file, which the user keeps. Begins and ends on the tabs.
Future<void> saveOwnData(WidgetTester tester) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('tab.me');
  await scrollTo(tester, find.byKey(const Key('me.privacy')));
  await tap('me.privacy');
  await tap('privacy.ownData');
  await tap('ownData.go');
  await tap('ownData.done');
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
}
