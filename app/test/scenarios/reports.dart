// SPDX-License-Identifier: AGPL-3.0-only

// How people report what somebody wrote to them, or a whole community, to the
// operators of the servers, from the message or the community to the receipt,
// and read later what came of it. Run against the mock core (test/) and by two
// people on two real servers (integration_test/), after which
// tests/e2e/wp10/app_report.py looks at what the operators have got; what came
// of a report is read on one of them (suspended_test.dart).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/reports/report_texts.dart';

import '../support/core_harness.dart';
import 'messages.dart';

/// Reports two messages of the private chat that is open to the operators of
/// both servers: [held], which the servers have too, from its menu, and with
/// it [unheld], for which there is only the word of the user. Ends up in the
/// chat.
Future<void> reportMessages(
  WidgetTester tester, {
  required String held,
  required String unheld,
  required ReportReason reason,
  required String comment,
}) async {
  const to = [OperatorKind.ownServer, OperatorKind.peerServer];
  await startToReport(tester, held);
  await _choose(tester, reason, to);
  await _tapFurtherDown(tester, 'report.messages');
  await pickMessage(tester, unheld);
  await _tap(tester, 'choose.done');
  await _send(tester, comment, to);
  await scrollTo(tester, find.text('1 条核对过了'));
  await scrollTo(tester, find.text('1 条没有办法核对'));
  await _tapFurtherDown(tester, 'receipt.done');
  await findMessage(tester, held);
}

/// Reports the community that is open to the operators [to], and ends up on
/// the page about it. [withPicture] has them get the only picture in its first
/// channel, too, which the servers have as well.
Future<void> reportCommunity(
  WidgetTester tester, {
  required ReportReason reason,
  required String comment,
  required List<OperatorKind> to,
  bool withPicture = false,
}) async {
  await _tap(tester, 'channels.profile');
  await pumpUntilFound(tester, _key('profile.members'));
  await _tapFurtherDown(tester, 'report.community');
  await _choose(tester, reason, to);
  if (withPicture) {
    await _tapFurtherDown(tester, 'report.messages');
    await pickPicture(tester);
    await _tap(tester, 'choose.done');
  }
  await _send(tester, comment, to);
  if (withPicture) await scrollTo(tester, find.text('1 条核对过了'));
  await _tapFurtherDown(tester, 'receipt.done');
  await pumpUntilFound(tester, _key('report.community'));
}

/// Reads what came of the report that the user sent last, which is about the
/// community [name] and for [reason]: [status]. From wherever the app is, and
/// back to the tabs.
Future<void> readWhatCameOfIt(
  WidgetTester tester, {
  required String name,
  required ReportReason reason,
  required String status,
}) async {
  await _backToTabs(tester);
  await _tap(tester, 'tab.me');
  await _tap(tester, 'me.reports');
  final reports = find.byType(ListRow);
  await pumpUntilFound(tester, reports);
  final report = reports.first;
  Finder on(String text) =>
      find.descendant(of: report, matching: find.text(text));
  final subject = '社群“$name”';
  final label = reason.label(tester.element(report));
  for (final text in [subject, label, status]) {
    expect(on(text), findsOneWidget);
  }
  await tapWhenFound(tester, report);
  await pumpUntilFound(tester, _key('handedIn.status'));
  await tester.pumpAndSettle();
  expect(find.text(status), findsOneWidget);
  await scrollTo(tester, _key('handedIn.subject'));
  expect(find.text(subject), findsOneWidget);
  await _backToTabs(tester);
}

Future<void> _backToTabs(WidgetTester tester) async {
  // While the page on top slides in, the tabs show below it.
  await tester.pumpAndSettle();
  while (_key('tab.me').evaluate().isEmpty) {
    await tapWhenFound(tester, find.byType(BackButton));
    await tester.pumpAndSettle();
  }
}

/// Goes on for [reason] to the page that sends the report, which says that
/// the operators [to] will get it.
Future<void> _choose(
  WidgetTester tester,
  ReportReason reason,
  List<OperatorKind> to,
) async {
  await _tap(tester, 'report.reason.${reason.name}');
  await _findOperators(tester, 'report', to);
}

/// Sends the report with [comment]; the receipt says that the operators [to]
/// have got it.
Future<void> _send(
  WidgetTester tester,
  String comment,
  List<OperatorKind> to,
) async {
  final field = _key('report.comment');
  await scrollTo(tester, field);
  await typeWhenFound(tester, field, comment);
  FocusManager.instance.primaryFocus?.unfocus();
  await tester.pump();
  await _tapFurtherDown(tester, 'report.send');
  await pumpUntilFound(tester, _key('receipt.number'));
  await scrollTo(tester, _key('receipt.to.${to.last.name}'));
  await _findOperators(tester, 'receipt', to);
}

/// Finds exactly the operators [to] on the page about the report, or on its
/// receipt.
Future<void> _findOperators(
  WidgetTester tester,
  String page,
  List<OperatorKind> to,
) async {
  Finder row(OperatorKind kind) => _key('$page.to.${kind.name}');
  await pumpUntilFound(tester, row(to.last));
  expect([
    for (final kind in OperatorKind.values)
      if (row(kind).evaluate().isNotEmpty) kind,
  ], to);
}

Finder _key(String key) => find.byKey(Key(key));

Future<void> _tap(WidgetTester tester, String key) =>
    tapWhenFound(tester, _key(key));

/// Taps what may be at the end of the long page that is open, which builds it
/// only once that comes near.
Future<void> _tapFurtherDown(WidgetTester tester, String key) async {
  await scrollTo(tester, _key(key));
  await _tap(tester, key);
}
