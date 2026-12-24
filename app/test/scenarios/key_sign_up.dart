// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "sign up with a key identity and use the app", run against
// the mock core (test/) and on the phones, on the mock core and on the real
// one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/shell/system_services.dart';

import '../support/core_harness.dart';
import 'first_start.dart';
import 'three_tabs.dart';

/// Signs up with a new key on [server], or on the official one, with [core],
/// which has no account yet: the risks, the 12 words, the check of what was
/// written down, and the registration. Then goes through the three tabs. Gives
/// the words. The phone does [system] for the app.
Future<List<String>> keySignUp(
  WidgetTester tester,
  UsirApp core, {
  String? server,
  SystemServices system = const NoSystemServices(),
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await firstStart(tester, core, system: system);
  if (server != null) await chooseServer(tester, server);
  await tap('welcome.key');
  await tap('keys.new');
  for (var risk = 0; risk < 3; risk++) {
    await tap('keys.risk.$risk');
  }
  await tap('keys.create');
  final words = await writeWordsDown(tester);
  await tap('keys.register');

  // The pages above the tabs close.
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  await visitTabs(tester);
  return words;
}

/// Writes down the 12 words of the new key that the page is about, and types
/// those that the app asks for. Gives them.
Future<List<String>> writeWordsDown(WidgetTester tester) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));

  await tap('keys.words');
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
    await typeWhenFound(tester, field, words[place - 1]);
  }
  await tap('keys.check');
  return words;
}
