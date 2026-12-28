// SPDX-License-Identifier: AGPL-3.0-only

// The scenarios "take a picture" and "take a name, change settings and find it
// all so again", run against the mock core (test/) and on the phones, on the
// mock core and on the real one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/core_harness.dart';
import '../support/pictures.dart';

/// Gives the account that the shell shows the picture that the user chooses on
/// their phone, which is of this [color] in its middle.
Future<void> takePicture(WidgetTester tester, {required Color color}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('tab.me');
  await tap('me.profile');
  await tap('profile.picture');
  await tap('picture.use');
  await seePicture(tester, on: find.byType(ProfileHeader), color: color);
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
  await seePicture(
    tester,
    on: find.byKey(const Key('me.profile')),
    color: color,
  );
}

/// Gives the account that the shell shows a name, changes one setting of the
/// account and one of the phone, each on its page, and finds everything as it
/// left it.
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

  Finder on(String row, String text) =>
      find.descendant(of: find.byKey(Key(row)), matching: find.text(text));

  await tap('tab.me');
  await tap('me.profile');
  await tap('profile.name');
  await typeWhenFound(tester, find.byKey(const Key('name.field')), '小鲍');
  await tap('name.save');
  await pumpUntilFound(tester, on('profile.name', '小鲍'));
  await goBack();
  await pumpUntilFound(tester, on('me.profile', '小鲍'));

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
  await pumpUntilFound(tester, on('me.language', 'English'));
}
