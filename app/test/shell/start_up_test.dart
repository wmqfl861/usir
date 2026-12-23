// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/shell/session_gate.dart';
import 'package:usir_app/shell/start_up.dart';

import '../support/page_goldens.dart';

const _tooNew = UsirError(
  kind: ErrorKind.unsupported,
  code: CoreErrorCodes.archiveTooNew,
  message: 'the archive is newer than the app',
);

void main() {
  setUpGoldens();

  pageGolden(
    'start_up_error',
    opened: false,
    page: () => StartUpErrorPage(error: _tooNew, onRetry: () {}),
  );

  testWidgets('waits for the core library, then shows the app', (tester) async {
    final opening = Completer<UsirApp>();
    await tester.pumpWidget(StartUp(open: () => opening.future));
    expect(find.byType(CircularProgressIndicator), findsNothing);
    await tester.pump(PageLoading.delay);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);

    opening.complete(MockUsirApp());
    await tester.pumpAndSettle();
    expect(find.byType(SessionGate), findsOneWidget);
  });

  testWidgets('says why it does not start, and tries again', (tester) async {
    var tries = 0;
    await tester.pumpWidget(
      StartUp(open: () async => ++tries == 1 ? throw _tooNew : MockUsirApp()),
    );
    await tester.pumpAndSettle();
    expect(find.byType(SessionGate), findsNothing);
    final context = tester.element(find.byType(PageError));
    expect(find.text(errorText(context, _tooNew)), findsOneWidget);

    await tester.tap(find.byKey(const Key('page.retry')));
    await tester.pumpAndSettle();
    expect(tries, 2);
    expect(find.byType(SessionGate), findsOneWidget);
  });

  testWidgets('an archive that is only out of reach for now', (tester) async {
    for (final error in const [
      MockErrors.archiveBusy,
      MockErrors.storageFull,
    ]) {
      var tries = 0;
      await tester.pumpWidget(
        StartUp(
          key: ValueKey(error.code),
          open: () async => ++tries == 1 ? throw error : MockUsirApp(),
        ),
      );
      await tester.pumpAndSettle();
      final context = tester.element(find.byType(PageError));
      expect(find.text(errorText(context, error)), findsOneWidget);
      // All that the page offers is to try again.
      expect(find.byType(UsirButton), findsOneWidget);
      await tester.tap(find.byKey(const Key('page.retry')));
      await tester.pumpAndSettle();
      expect(find.byType(SessionGate), findsOneWidget);
    }
  });

  testWidgets('a library that does not load is no blank screen', (
    tester,
  ) async {
    await tester.pumpWidget(
      StartUp(open: () async => throw ArgumentError('no library')),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isArgumentError);
    expect(find.byKey(const Key('page.retry')), findsOneWidget);
  });
}
