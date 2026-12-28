// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "everything goes from the old phone to the new one, side by
// side", run against the mock core (test/) and on this machine with the real
// core library and a real server (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/moving/migration_page.dart';
import 'package:usir_app/features/scan/code_scanner.dart';

import '../support/core_harness.dart';
import 'google_sign_up.dart';
import 'see_own_account.dart';
import 'two_phones.dart';

/// The account on the first of [phones], which logs in with Google, moves to
/// the other one, where it has been before. The first phone scans the QR code
/// of the other one, on which the user types the digits that the first one
/// shows, and everything goes over. The first one says from then on to go on
/// with the other one, until that has the account.
///
/// In the end the shell shows the other phone, with the same QR code for
/// contacts as the first one had.
Future<void> moveFaceToFace(WidgetTester tester, TwoPhones phones) async {
  Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
  Future<T> see<T extends Widget>(Finder there) async {
    await pumpUntilFound(tester, there);
    return tester.widget<T>(there);
  }

  await phones.useFirst();
  final ownCode = await seeOwnCode(tester);

  await phones.useOther();
  await tap('banner.readOnly');
  await tap('readOnly.logIn');
  await logInWithGoogle(tester);
  await tap('moving.phone');
  final shown = await see<QrCodeImage>(find.byKey(const Key('migration.code')));

  await phones.useFirst();
  await tap('newPhone.strip');
  await tap('newPhone.send');
  // The camera sees it.
  final scanner = await see<CodeScanner>(find.byType(CodeScanner));
  scanner.onCode(shown.data);
  await tap('send.go');
  final digits = await see<DigitsToType>(find.byType(DigitsToType));

  await phones.useOther();
  await typeWhenFound(
    tester,
    find.byKey(const Key('migration.field')),
    digits.digits,
  );
  await tap('migration.done');

  await phones.useFirst();
  await tap('migration.done');
  await tapWhenFound(tester, find.byType(BackButton));
  await pumpUntilFound(tester, find.text('都传过去了，去新手机上点“开始使用”'));

  await phones.useOther();
  await tap('moving.start');
  await pumpUntilFound(tester, find.byKey(const Key('tab.messages')));

  await phones.useFirst();
  await pumpUntilFound(tester, find.byKey(const Key('banner.readOnly')));
  await pumpUntilGone(tester, find.byKey(const Key('newPhone.strip')));

  await phones.useOther();
  expect(await seeOwnCode(tester), ownCode);
}
