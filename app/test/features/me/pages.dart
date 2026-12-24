// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages behind the Me tab share.

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/platform/push.dart';
import 'package:usir_app/platform/updates.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';

export '../../support/clipboard.dart';

/// Starts the app in Chinese with [page] as its first page, on [phone], at
/// [pictureTime]. [auth] is there in place of the usual mock; [push] is what
/// the phone does about notices of new messages, [updates] those of the app
/// from the website.
Future<MockUsirApp> showOn(
  WidgetTester tester,
  MockPhone phone,
  Widget page, {
  MockAuthApi? auth,
  PhonePush? push,
  AppUpdates? updates,
}) async {
  final core = MockUsirApp(phone: phone, auth: auth);
  await showCore(tester, core, page, push: push, updates: updates);
  return core;
}

/// The same on [core].
Future<void> showCore(
  WidgetTester tester,
  MockUsirApp core,
  Widget page, {
  PhonePush? push,
  AppUpdates? updates,
}) => withClock(Clock.fixed(pictureTime), () async {
  await tester.pumpWidget(
    UsirShell(
      // A new state every time.
      key: UniqueKey(),
      core: core,
      system: FakeSystem(core),
      push: push,
      updates: updates,
      locale: const Locale('zh'),
      home: page,
    ),
  );
  await settle(tester);
});

/// The settings of [phone] now.
Settings settingsOf(MockPhone phone) => phone.settings.value;

/// Whether the switch in [row] is on, and whether it takes a tap.
(bool isOn, bool canChange) switchIn(WidgetTester tester, Finder row) {
  final found = tester.widget<Switch>(
    find.descendant(of: row, matching: find.byType(Switch)),
  );
  return (found.value, found.onChanged != null);
}
