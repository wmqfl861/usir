// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages behind the Me tab share.

import 'package:clock/clock.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';

/// Starts the app in Chinese with [page] as its first page, on [phone], at
/// [pictureTime].
Future<MockUsirApp> showOn(
  WidgetTester tester,
  MockPhone phone,
  Widget page,
) async {
  final core = MockUsirApp(phone: phone);
  await withClock(Clock.fixed(pictureTime), () async {
    await tester.pumpWidget(
      UsirShell(
        // A new state every time.
        key: UniqueKey(),
        core: core,
        system: FakeSystem(core),
        locale: const Locale('zh'),
        home: page,
      ),
    );
    await settle(tester);
  });
  return core;
}

/// The settings of [phone] now.
Settings settingsOf(MockPhone phone) => phone.settings.value;

/// Whether the switch in [row] is on, and whether it takes a tap.
(bool isOn, bool canChange) switchIn(WidgetTester tester, Finder row) {
  final found = tester.widget<Switch>(
    find.descendant(of: row, matching: find.byType(Switch)),
  );
  return (found.value, found.onChanged != null);
}

/// What the device puts on the clipboard, the latest last.
List<String> watchClipboard(WidgetTester tester) {
  final copied = <String>[];
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    },
  );
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      null,
    ),
  );
  return copied;
}
