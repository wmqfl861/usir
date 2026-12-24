// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "change settings and find them so again", run against the mock
// core (test/) and on the phones, on the mock core and on the real one with a
// real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/core_harness.dart';

/// Changes one setting of the account that the shell shows and one of the
/// phone, on their pages, and finds both as it left them.
Future<void> changeSettings(WidgetTester tester) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> open(String key) async {
    await scrollTo(tester, find.byKey(Key(key)));
    await tap(key);
  }

  Future<void> goBack() async {
    await tapWhenFound(tester, find.byType(BackButton));
    await tester.pumpAndSettle();
  }

  await tap('tab.me');
  await open('me.notifications');
  await tap('notifications.senderAndText');
  await goBack();
  // The page asks the core library again.
  await open('me.notifications');
  await pumpUntilFound(
    tester,
    find.byWidgetPredicate(
      (widget) =>
          widget is ChoiceRow &&
          widget.key == const Key('notifications.senderAndText') &&
          widget.selected,
    ),
  );
  await goBack();

  await open('me.language');
  await tap('language.english');
  await goBack();
  await pumpUntilFound(
    tester,
    find.descendant(
      of: find.byKey(const Key('me.language')),
      matching: find.text('English'),
    ),
  );
}
