// SPDX-License-Identifier: AGPL-3.0-only

// PushApi against the core library built for this machine (`cargo build -p
// usir-ffi` in core/ first), without an account: the core library keeps where
// the phone is reached. What needs messages and conversations is not
// implemented yet and says so.
@Tags(['host-core'])
library;

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/push.dart';

import '../support/core_harness.dart';

final _throwsUnsupported = throwsA(
  isA<UsirError>().having((e) => e.kind, 'kind', ErrorKind.unsupported),
);

void main() {
  setUpAll(loadHostCore);

  late PushApi push;
  setUp(() async {
    final dir = await Directory.systemTemp.createTemp('usir-host-core-');
    addTearDown(() => dir.delete(recursive: true));
    final core = await UsirApp.open(
      config: const AppConfig(appVersion: '0.0.0', locale: 'zh-Hans'),
      host: HostServices(
        dataDir: dir.path,
        cacheDir: dir.path,
        network: NetworkKind.unknown,
        foreground: true,
      ),
    );
    addTearDown(core.dispose);
    push = core.push();
    addTearDown(push.dispose);
  });

  test('says by which way notices are to come', () async {
    final states = StreamIterator(push.state());
    addTearDown(states.cancel);
    Future<PushState> next() async {
      expect(await states.moveNext(), isTrue);
      return states.current;
    }

    expect(await next(), const PushState(registered: false));
    await push.register(
      target: const PushTarget.webPush(endpoint: 'https://ntfy.sh/up'),
    );
    const way = PushWay.unifiedPush(service: 'ntfy.sh');
    // No server knows it before somebody has logged in.
    expect(await next(), const PushState(way: way, registered: false));

    // It stays when the next one cannot be used.
    await expectLater(
      push.register(
        target: const PushTarget.webPush(endpoint: 'https://a.example/up'),
      ),
      throwsA(
        isA<UsirError>().having(
          (e) => e.code,
          'code',
          'USIR_PUSH_SERVICE_NOT_SUPPORTED',
        ),
      ),
    );
    await push.unregister();
    expect(await next(), const PushState(registered: false));
  });

  test('nothing is unread', () async {
    expect(await push.badge().first, 0);
  });

  test('the rest is not implemented yet', () async {
    for (final call in <Future<Object?> Function()>[
      () => push.received(roomId: '!room:usir.test', eventId: r'$event'),
      () => push.placeOf(roomId: '!room:usir.test'),
    ]) {
      await expectLater(call(), _throwsUnsupported);
    }
  });
}
