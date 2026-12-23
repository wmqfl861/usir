// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/main_mock.dart' as mock_app;

void main() {
  testWidgets('the app runs on the demo data', (tester) async {
    mock_app.main();
    await tester.pumpAndSettle();
    // What the operator announces comes first.
    await tester.tap(find.byKey(const Key('announcements.seen')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('tab.me')));
    await tester.pumpAndSettle();
    expect(find.text(DemoPerson.me.nickname!), findsOneWidget);
  });
}
