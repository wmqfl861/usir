// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "log in on another phone, and come back", run against the mock
// core (test/) and on this machine with the real core library and a real
// server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/shell/system_services.dart';

import '../support/core_harness.dart';
import 'first_start.dart';

/// Somebody logs in to the account that the shell shows, a key identity with
/// [words] on the phone with [core], on a phone of their own, with [other],
/// which has no account yet. The user hears of it on their phone, and stops
/// them.
///
/// Then the user logs in there themselves, and the account moves there. What
/// was on their first phone can still be read on it, and is in use again once
/// they have logged in on that one as before. The shell shows it in the end,
/// and the phone does [system] for it.
Future<void> changePhones(
  WidgetTester tester, {
  required UsirApp core,
  required UsirApp other,
  required List<String> words,
  String? server,
  SystemServices system = const NoSystemServices(),
}) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<void> comes(String key) =>
      pumpUntilFound(tester, find.byKey(Key(key)));

  // The other phone does not take the account over before it says so.
  await firstStart(tester, other);
  if (server != null) await chooseServer(tester, server);
  await tap('welcome.key');
  await tap('keys.logIn');
  await _logIn(tester, words);

  await showApp(tester, core, system: system);
  await tap('newPhone.strip');
  await tap('newPhone.remove');
  await tap('dialog.confirm');
  await tap('newPhone.done');
  await comes('tab.messages');
  await tester.pumpAndSettle();
  await pumpUntilGone(tester, find.byKey(const Key('newPhone.strip')));

  // It has the key all the same, which is enough to try again.
  await showApp(tester, other);
  await tap('waitingKey.go');
  await _use(tester);

  await showApp(tester, core, system: system);
  await tap('banner.readOnly');
  await tap('readOnly.logIn');
  await _logIn(tester, words);
  await _use(tester);

  await showApp(tester, other);
  await comes('banner.readOnly');
  await showApp(tester, core, system: system);
  await comes('tab.messages');
}

/// Logs in with [words]. The account is on another phone still.
Future<void> _logIn(WidgetTester tester, List<String> words) async {
  await typeWhenFound(
    tester,
    find.byKey(const Key('keys.mnemonic')),
    words.join(' '),
  );
  await tapWhenFound(tester, find.byKey(const Key('keys.logInWithWords')));
}

/// Goes on without the messages of the phone that has the account, which
/// comes to this one.
Future<void> _use(WidgetTester tester) async {
  await tapWhenFound(tester, find.byKey(const Key('moving.start')));
  await tapWhenFound(tester, find.byKey(const Key('dialog.confirm')));
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));
  await tester.pumpAndSettle();
  await pumpUntilGone(tester, find.byKey(const Key('banner.readOnly')));
}
