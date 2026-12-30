// SPDX-License-Identifier: AGPL-3.0-only

// The scenario "the operator of the server has suspended the account", run
// against the mock core (test/) and against the real one with a real server
// (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/features/account/read_only_page.dart';
import 'package:usir_app/features/reports/report_texts.dart';

import '../support/core_harness.dart';

/// Finds out on the tab "Me" that the account is suspended, reads that it is
/// for [reason], what the operator wrote, [message], that the user can
/// appeal, and to which [address] of the operator, and comes back.
Future<void> readWhySuspended(
  WidgetTester tester, {
  required ReportReason reason,
  required String message,
  required String address,
}) async {
  await tapWhenFound(tester, find.byKey(const Key('tab.me')));
  await tapWhenFound(tester, find.byKey(const Key('banner.readOnly')));
  await pumpUntilFound(tester, find.text('账号被暂停了'));
  final page = tester.element(find.byType(ReadOnlyPage));
  expect(find.text(reason.label(page)), findsOneWidget);
  expect(find.text(message), findsOneWidget);
  expect(find.text('可以申诉'), findsOneWidget);
  await bringIntoView(tester, find.text(address));
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
}
