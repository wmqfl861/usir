// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages for signing up and logging in share.

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/platform/push.dart';
import 'package:usir_app/platform/updates.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';

/// The two servers in these tests: the official one, and one that somebody
/// else runs.
const official = UsirConstants.officialServerName;
const own = 'chat.example.org';

/// How to reach the operator of [own].
const ownContact = OperatorContact(
  email: 'help@example.org',
  page: 'https://example.org/help',
);

/// The email address in these tests.
const address = 'me@example.org';

/// A phone without an account that reaches [servers].
MockUsirApp newPhone({List<MockServer>? servers}) =>
    MockUsirApp(phone: MockPhone(servers: servers ?? [MockServer()]));

/// Starts the app in Chinese on [core], [at] a time that is [pictureTime]
/// unless the test says another. [push] is what the phone does about notices
/// of new messages, [updates] those of the app from the website.
Future<void> startApp(
  WidgetTester tester,
  MockUsirApp core, {
  SystemServices? system,
  PhonePush? push,
  AppUpdates? updates,
  DateTime? at,
}) => withClock(Clock.fixed(at ?? pictureTime), () async {
  await tester.pumpWidget(
    UsirShell(
      // A new state every time.
      key: UniqueKey(),
      core: core,
      system: system ?? FakeSystem(core),
      push: push,
      updates: updates,
      locale: const Locale('zh'),
    ),
  );
  await settle(tester);
});

/// From the first page to the one that asks for the code, which goes to
/// [to].
Future<void> askForCode(
  WidgetTester tester, {
  LoginMethod method = LoginMethod.email,
  String to = address,
}) async {
  await tapOn(tester, key('welcome.${method.name}'));
  await typeInto(tester, key('address.field'), to);
  await tapOn(tester, key('address.send'));
}
