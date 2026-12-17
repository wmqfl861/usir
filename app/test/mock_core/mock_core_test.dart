// SPDX-License-Identifier: AGPL-3.0-only

// The mock core behaves like the real one where the app can tell, and the
// throwing stand-in catches calls that bypass it.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/selfcheck.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_task.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

void main() {
  setUpAll(installThrowingCore);

  test('a stream gives the current value first, then the changes', () async {
    final core = MockUsirApp();
    final states = <SessionPhase>[];
    final subscription = core.sessionState().listen(
      (state) => states.add(state.phase),
    );
    await pumpEventQueue();
    core.session.value = const SessionState(
      phase: SessionPhase.signedIn,
      userId: '@a:usir.test',
    );
    await pumpEventQueue();
    await subscription.cancel();
    expect(states, [SessionPhase.signedOut, SessionPhase.signedIn]);

    // A later listener starts from the value as it is now.
    expect((await core.sessionState().first).phase, SessionPhase.signedIn);
  });

  test('opens the links it knows and rejects the others', () async {
    final core = MockUsirApp(
      links: {
        'usir://u/alice': const LinkTarget.user(userId: '@alice:usir.test'),
      },
    );
    expect(
      await core.openLink(link: 'usir://u/alice'),
      const LinkTarget.user(userId: '@alice:usir.test'),
    );
    await expectLater(
      core.openLink(link: 'https://example.org/'),
      throwsA(
        isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.invalidInput),
      ),
    );
  });

  test('hands out the same interface objects every time', () {
    final core = MockUsirApp();
    expect(core.chats(), same(core.chats()));
    expect(core.isDisposed, isFalse);
    core.dispose();
    expect(core.isDisposed, isTrue);
  });

  test('a task reports progress, can be cancelled and ends', () async {
    final task = MockTaskHandle();
    final seen = <BigInt>[];
    final done = task.progress().forEach((p) => seen.add(p.done));
    task.report(TaskProgress(done: BigInt.one, stage: 'copy'));
    task.finish();
    await done;
    await task.wait();
    expect(seen, [BigInt.one]);

    final cancelled = MockTaskHandle();
    await cancelled.cancel();
    expect(cancelled.cancelRequested, isTrue);
    await expectLater(
      cancelled.wait(),
      throwsA(
        isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.cancelled),
      ),
    );
  });

  test('calls that bypass the mock core fail loudly', () {
    expect(
      () => runSelfcheck(dir: '/tmp'),
      throwsA(
        isA<StateError>().having(
          (e) => e.message,
          'message',
          contains('crateApiSelfcheckRunSelfcheck'),
        ),
      ),
    );
    expect(
      () => UsirApp.open(
        config: const AppConfig(appVersion: '0', locale: 'zh'),
        host: const HostServices(
          dataDir: '/tmp',
          cacheDir: '/tmp',
          foreground: true,
          network: NetworkKind.unknown,
        ),
      ),
      throwsStateError,
    );
  });
}
