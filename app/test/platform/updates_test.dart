// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/generated/api/updates.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_updates.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/platform/updates.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = binding.defaultBinaryMessenger;
  const system = MethodChannel('org.usir.app/updates');

  final version = AppUpdate(
    versionName: '1.2.0',
    notes: const {'zh-Hans': '修了几处', 'en': 'Several fixes'},
    size: BigInt.from(1000),
    publishedAtMs: 1797465600000,
    mandatory: false,
  );

  late MockUpdatesApi api;

  /// What the phone was to install.
  final installed = <Object?>[];
  late bool canInstall;

  setUp(() {
    api = MockUpdatesApi();
    installed.clear();
    canInstall = true;
    messenger.setMockMethodCallHandler(system, (call) async {
      if (call.method == 'installed') return {'versionCode': 11, 'sdk': 29};
      installed.add(call.arguments);
      return canInstall;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(system, null));
  });

  Future<AppUpdates> start() async {
    final core = _Core(api);
    final updates = await AppUpdates.start(core);
    addTearDown(updates.dispose);
    expect(core.installed, InstalledApp(versionCode: BigInt.from(11), sdk: 29));
    await pumpEventQueue();
    return updates;
  }

  Future<void> report(int done) async {
    api.downloads.last.report(
      TaskProgress(
        done: BigInt.from(done),
        total: BigInt.from(1000),
        stage: 'download',
      ),
    );
    await pumpEventQueue();
  }

  void show(AppLifecycleState state) =>
      binding.handleAppLifecycleStateChanged(state);

  test('looks at the start and whenever the app comes back', () async {
    final updates = await start();
    expect(api.looks, 1);
    expect(updates.newest.value, isNull);

    api.published = version;
    show(AppLifecycleState.inactive);
    show(AppLifecycleState.resumed);
    await pumpEventQueue();
    expect(api.looks, 1);

    // A day later the website is down.
    api
      ..isDue = true
      ..problem = MockErrors.offline;
    show(AppLifecycleState.inactive);
    show(AppLifecycleState.resumed);
    await pumpEventQueue();
    expect(api.looks, 2);
    expect(updates.newest.value, isNull);

    // Whoever asks hears of it.
    await expectLater(updates.look(), throwsA(MockErrors.offline));
    api.problem = null;
    expect(await updates.look(), version);
    expect(updates.newest.value, version);
  });

  test('brings a version and has the phone install it', () async {
    api.published = version;
    final updates = await start();
    expect(updates.progress.value, isNull);

    final first = updates.update();
    final second = updates.update();
    await pumpEventQueue();
    await report(250);
    expect(updates.progress.value, 0.25);
    expect(installed, isEmpty);
    api.downloads.single.finish();
    expect(await first, isTrue);
    expect(await second, isTrue);
    expect(updates.progress.value, isNull);
    expect(installed.toSet(), {'/cache/updates/usir.apk'});

    // Whoever has not gone through with it can do so at once.
    installed.clear();
    expect(await updates.update(), isTrue);
    expect(installed, ['/cache/updates/usir.apk']);
  });

  test('says when the phone installs nothing', () async {
    api
      ..published = version
      ..hasPackage = true;
    canInstall = false;
    final updates = await start();
    expect(await updates.update(), isFalse);
  });

  test('takes no package of another app', () async {
    api
      ..published = version
      ..hasPackage = true;
    final updates = await start();
    messenger.setMockMethodCallHandler(
      system,
      (_) async => throw PlatformException(code: 'other app'),
    );
    await expectLater(
      updates.update(),
      throwsA(
        isA<UsirError>().having(
          (e) => e.code,
          'code',
          MockUpdateErrors.packageRefused.code,
        ),
      ),
    );
  });

  test('does not open the installer over another app', () async {
    api.published = version;
    final updates = await start();
    final done = updates.update();
    await pumpEventQueue();
    show(AppLifecycleState.inactive);
    addTearDown(() => show(AppLifecycleState.resumed));
    api.downloads.single.finish();
    expect(await done, isFalse);
    expect(installed, isEmpty);
  });

  test('can be stopped, and tried again after an error', () async {
    api.published = version;
    final updates = await start();
    updates.cancel();
    final stopped = expectLater(
      updates.update(),
      throwsA(MockErrors.cancelled),
    );
    await pumpEventQueue();
    await report(100);
    updates.cancel();
    await stopped;
    expect(updates.progress.value, isNull);

    final refused = expectLater(
      updates.update(),
      throwsA(MockUpdateErrors.packageRefused),
    );
    await pumpEventQueue();
    api.downloads.last.finish(MockUpdateErrors.packageRefused);
    await refused;
    expect(installed, isEmpty);

    final done = updates.update();
    await pumpEventQueue();
    api.downloads.last.finish();
    expect(await done, isTrue);
    expect(api.downloads, hasLength(3));
  });

  test('fails in an app that the store updates', () async {
    await expectLater(
      AppUpdates.start(MockUsirApp()),
      throwsA(
        isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.unsupported),
      ),
    );
    // This one is no app from the website either.
    expect(isFromWebsite, isFalse);
  });
}

/// Remembers which app has asked.
class _Core extends MockUsirApp {
  _Core(MockUpdatesApi updates) : super(updatesApi: updates);

  InstalledApp? installed;

  @override
  Future<UpdatesApi> updates({required InstalledApp installed}) {
    this.installed = installed;
    return super.updates(installed: installed);
  }
}
