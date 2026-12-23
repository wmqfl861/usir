// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "sign up with a key identity and use the app", run against
// the mock core (test/) and on the phones (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/design/design.dart';

import '../support/core_harness.dart';
import 'first_start.dart';
import 'three_tabs.dart';

/// Signs up with a new key on the official server of [core], which has no
/// account yet: the risks, the 12 words, the check of what was written
/// down, and the registration. Then goes through the three tabs.
Future<void> keySignUp(WidgetTester tester, UsirApp core) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await firstStart(tester, core);
  await tap('welcome.key');
  await tap('keys.new');
  for (var risk = 0; risk < 3; risk++) {
    await tap('keys.risk.$risk');
  }
  await tap('keys.create');
  await tap('keys.words');

  // Write the words down.
  await pumpUntilFound(tester, find.byKey(const Key('keys.place.1')));
  final words = [
    for (var place = 1; place <= 12; place++)
      tester.widget<WholeText>(find.byKey(Key('keys.place.$place'))).text,
  ];
  await tap('keys.written');

  await pumpUntilFound(tester, find.byKey(const Key('keys.word.0')));
  await tester.pumpAndSettle();
  for (var index = 0; index < 3; index++) {
    final field = find.byKey(Key('keys.word.$index'));
    final label = tester
        .widget<LabeledField>(
          find.ancestor(of: field, matching: find.byType(LabeledField)),
        )
        .label;
    final place = int.parse(RegExp(r'\d+').firstMatch(label)!.group(0)!);
    await tester.enterText(field, words[place - 1]);
    await tester.pump();
  }
  await tap('keys.check');
  await tap('keys.register');

  // The pages above the tabs close.
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  await visitTabs(tester, core);
}
