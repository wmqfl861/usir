// SPDX-License-Identifier: AGPL-3.0-only

// The mock of PushApi keeps the registration as
// core/usir-ffi/src/api/push.rs documents.

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/push.dart';
import 'package:usir_app/core_api/mock/mock_push.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

PushTarget _at(String endpoint) => PushTarget.webPush(endpoint: endpoint);

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

void main() {
  late MockPushApi mock;
  late PushApi push;
  setUp(() {
    final core = MockUsirApp();
    mock = core.pushApi;
    push = core.push();
  });

  test('the state follows the target', () async {
    final states = <PushState>[];
    final listener = push.state().listen(states.add);
    addTearDown(listener.cancel);

    await push.register(
      target: PushTarget.apple(token: Uint8List(32), sandbox: false),
    );
    mock.reachable = false;
    await push.register(target: _at('https://ntfy.sh/up'));
    // The same again changes nothing, whether the server knows it or not.
    await push.register(target: _at('https://ntfy.sh/up'));
    mock.reachable = true;
    await push.register(target: _at('https://ntfy.sh/up'));
    await push.unregister();
    await pumpEventQueue();

    const ntfy = PushWay.unifiedPush(service: 'ntfy.sh');
    expect(states.toSet().toList(), const [
      PushState(registered: false),
      PushState(way: PushWay.apple(), registered: true),
      PushState(way: ntfy, registered: false),
      PushState(way: ntfy, registered: true),
    ]);
    expect(states.last, const PushState(registered: false));
  });

  test('a push service that the gateway does not know is refused', () async {
    await push.register(target: _at('https://fcm.googleapis.com/fcm/send/a:b'));
    for (final other in [
      'https://push.example/up',
      'https://ntfy.sh:8443/up',
    ]) {
      await expectLater(
        push.register(target: _at(other)),
        _throwsUsir('USIR_PUSH_SERVICE_NOT_SUPPORTED', ErrorKind.unsupported),
      );
    }
    await expectLater(
      push.register(target: _at('http://ntfy.sh/up')),
      _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
    );
    expect(
      await push.state().first,
      const PushState(way: PushWay.google(), registered: true),
    );
  });

  test(
    'a signal in the foreground shows a notice unless the user is there',
    () async {
      mock.onScreen.add('!open:usir.test');
      expect(
        await push.received(roomId: '!open:usir.test', eventId: r'$1'),
        isFalse,
      );
      expect(
        await push.received(roomId: '!other:usir.test', eventId: r'$2'),
        isTrue,
      );
      expect(mock.signals, [
        ('!open:usir.test', r'$1'),
        ('!other:usir.test', r'$2'),
      ]);
    },
  );

  test('a tap leads to the conversation', () async {
    const chat = NoticePlace.chat(chatId: 'chat');
    mock.places['!chat:usir.test'] = chat;
    expect(await push.placeOf(roomId: '!chat:usir.test'), chat);
    expect(await push.placeOf(roomId: '!gone:usir.test'), isNull);
  });

  test('the icon shows how much is unread', () async {
    mock.unread.value = 3;
    expect(await push.badge().first, 3);
  });
}
