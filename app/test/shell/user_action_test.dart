// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_task.dart';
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

  group('a task', () {
    test('says how far it is, and gives what came of it', () async {
      final action = UserTask();
      final task = MockTaskHandle();
      final heard = <double?>[];
      late String outcome;
      final running = action.run(() async {
        outcome = await action.follow(
          task.wait().then((_) => 'done'),
          progress: task.progress(),
          stop: task.cancel,
        );
      });
      expect(action.running, isTrue);
      expect(action.progress, isNull);
      action.addListener(() => heard.add(action.part));

      task.report(_at(0));
      await pumpEventQueue();
      expect(action.progress!.stage, 'files');
      task.report(_at(1, of: 4));
      await pumpEventQueue();
      expect(action.part, 0.25);
      task.report(_at(4, of: 4));
      await pumpEventQueue();
      task.finish();
      expect(await running, isTrue);
      expect(outcome, 'done');
      expect(action.progress, isNull);
      expect(action.canStop, isFalse);
      expect(heard, [null, 0.25, 1, null]);
    });

    test('can be stopped once, and that is no error', () async {
      final action = UserTask();
      final task = MockTaskHandle();
      final begun = Completer<void>();
      final running = action.run(() async {
        await begun.future;
        await action.follow(
          task.wait(),
          progress: task.progress(),
          stop: task.cancel,
        );
      });
      // There is nothing to stop before the core library has begun.
      expect(action.canStop, isFalse);
      expect(action.isUnderWay, isFalse);
      await action.stop();
      expect(action.running, isTrue);
      begun.complete();
      await pumpEventQueue();

      expect(action.canStop, isTrue);
      expect(action.isUnderWay, isTrue);
      final stopping = action.stop();
      expect(action.canStop, isFalse);
      await stopping;
      expect(await running, isFalse);
      expect(task.cancelRequested, isTrue);
      expect(action.error, isNull);
      expect(action.isUnderWay, isFalse);
    });

    test('keeps why it failed', () async {
      final action = UserTask();
      final task = MockTaskHandle();
      final running = action.run(
        () => action.follow(
          task.wait(),
          progress: task.progress(),
          stop: task.cancel,
        ),
      );
      task
        ..report(_at(1, of: 4))
        ..finish(_offline);
      expect(await running, isFalse);
      expect(action.error, _offline);
      expect(action.progress, isNull);
    });

    test('goes on without its page', () async {
      final action = UserTask();
      final task = MockTaskHandle();
      final running = action.run(
        () => action.follow(
          task.wait(),
          progress: task.progress(),
          stop: task.cancel,
        ),
      );
      action.dispose();
      task
        ..report(_at(1, of: 4))
        ..finish();
      expect(await running, isTrue);
    });
  });
}

TaskProgress _at(int done, {int? of}) => TaskProgress(
  done: BigInt.from(done),
  total: of == null ? null : BigInt.from(of),
  stage: 'files',
);
