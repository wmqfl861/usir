// SPDX-License-Identifier: AGPL-3.0-only

// PushApi against the core library built for this machine (`cargo build -p
// usir-ffi` in core/ first): the streams give what holds without push, and
// the other functions are not implemented yet and say so.
@Tags(['host-core'])
library;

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

  test('nothing comes yet, and nothing is unread', () async {
    expect(await push.state().toList(), const [PushState(registered: false)]);
    expect(await push.badge().toList(), [0]);
  });

  test('the rest is not implemented yet', () async {
    const target = PushTarget.webPush(endpoint: 'https://ntfy.sh/up');
    for (final call in <Future<Object?> Function()>[
      () => push.register(target: target),
      push.unregister,
      () => push.received(roomId: '!room:usir.test', eventId: r'$event'),
      () => push.placeOf(roomId: '!room:usir.test'),
    ]) {
      await expectLater(call(), _throwsUnsupported);
    }
  });
}
