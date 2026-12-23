// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/shell/user_action.dart';

import '../support/in_app.dart';

const _offline = UsirError(
  kind: ErrorKind.network,
  code: 'USIR_CLIENT_NETWORK',
  message: 'offline',
);

const _cancelled = UsirError(
  kind: ErrorKind.cancelled,
  code: 'USIR_CLIENT_CANCELLED',
  message: 'cancelled',
);

void main() {
  test('a second tap does nothing while the first one works', () async {
    final action = UserAction();
    final first = Completer<void>();
    var runs = 0;
    Future<void> work() {
      runs++;
      return first.future;
    }

    final running = action.run(work);
    expect(action.running, isTrue);
    expect(await action.run(work), isFalse);
    expect(runs, 1);
    first.complete();
    expect(await running, isTrue);
    expect(action.running, isFalse);
    expect(await action.run(() async {}), isTrue);
  });

  test(
    'it keeps the error until the next run, or until it is cleared',
    () async {
      final action = UserAction();
      expect(await action.run(() async => throw _offline), isFalse);
      expect(action.error, _offline);

      final next = Completer<void>();
      final running = action.run(() => next.future);
      expect(action.error, isNull);
      next.complete();
      await running;

      await action.run(() async => throw _offline);
      action.clear();
      expect(action.error, isNull);
    },
  );

  test('what the user cancelled is no error', () async {
    final action = UserAction();
    expect(await action.run(() async => throw _cancelled), isFalse);
    expect(action.error, isNull);
  });

  test('it tells its listeners, and stops when the page is gone', () async {
    final action = UserAction();
    final heard = <bool>[];
    action.addListener(() => heard.add(action.running));
    await action.run(() async {});
    expect(heard, [true, false]);

    final late = Completer<void>();
    final running = action.run(() => late.future);
    action.dispose();
    late.complete();
    expect(await running, isTrue);
    expect(heard, [true, false, true]);
  });

  testWidgets('a bug in the app is reported and does not block the page', (
    tester,
  ) async {
    final action = UserAction();
    addTearDown(action.dispose);
    await pumpInApp(tester, ActionError(action: action));
    expect(await action.run(() async => throw StateError('bug')), isFalse);
    expect(tester.takeException(), isStateError);
    expect(action.running, isFalse);
    await tester.pump();
    expect(find.textContaining('USIR_APP_UNEXPECTED'), findsOneWidget);
  });

  testWidgets('ActionError lets the page find its own words', (tester) async {
    final action = UserAction();
    addTearDown(action.dispose);
    await pumpInApp(
      tester,
      ActionError(
        action: action,
        describe: (context, error) => 'about ${error.code}',
      ),
    );
    await action.run(() async => throw _offline);
    await tester.pump();
    expect(find.text('about USIR_CLIENT_NETWORK'), findsOneWidget);
  });
}
