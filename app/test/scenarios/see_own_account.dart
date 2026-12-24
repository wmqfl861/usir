// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "look at how the account is": its QR code, what brings it
// back when the phone is lost, and the phones that are logged in to it. Run
// against the mock core (test/) and on the phones, on the mock core and on
// the real one with a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/core_harness.dart';

/// Shows the QR code of the account that the shell shows, and gives what it
/// says: contacts know the account by that. For a key identity the core library
/// first checks what the server shows of it.
Future<String> seeOwnCode(WidgetTester tester) async {
  await tapWhenFound(tester, find.byKey(const Key('tab.me')));
  final image = await _open<QrCodeImage>(
    tester,
    'me.code',
    find.byKey(const Key('code.image')),
  );
  return image.data;
}

/// Sees that the account of the shell, which has just been made and keeps a
/// recovery key, is as it should be, and that this phone is its only one.
Future<void> seeOwnAccount(WidgetTester tester) async {
  await seeOwnCode(tester);
  await _open(
    tester,
    'me.account',
    find.descendant(
      of: find.byKey(const Key('account.recovery')),
      matching: find.text('已设'),
    ),
  );
  await _open(tester, 'me.devices', find.text('没有别的设备登录着这个账号。'));
}

/// Opens the page behind [row] of the page "Me", sees on it what [there] finds
/// and gives it, and comes back.
Future<T> _open<T extends Widget>(
  WidgetTester tester,
  String row,
  Finder there,
) async {
  await scrollTo(tester, find.byKey(Key(row)));
  await tapWhenFound(tester, find.byKey(Key(row)));
  await pumpUntilFound(tester, there);
  final seen = tester.widget<T>(there);
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
  return seen;
}
