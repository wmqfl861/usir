// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/platform/background.dart';

void main() {
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;

  /// What BackgroundChannel.swift does when the app has left the screen.
  /// Answers when it would tell the system.
  Future<void> leave() async {
    const codec = StandardMethodCodec();
    final answer = Completer<ByteData?>();
    await messenger.handlePlatformMessage(
      'org.usir.app/background',
      codec.encodeMethodCall(const MethodCall('rest')),
      answer.complete,
    );
    codec.decodeEnvelope((await answer.future)!);
  }

  test('the system hears that the core library rests, not before', () async {
    final core = MockUsirApp();
    addTearDown(core.dispose);
    final rests = Completer<void>();
    core.rest = () {
      expect(core.foreground, isFalse);
      return rests.future;
    };
    restBeforeSuspension(core);
    expect(core.foreground, isTrue);

    var suspended = false;
    final left = leave().then((_) => suspended = true);
    await pumpEventQueue();
    expect(core.foreground, isFalse);
    expect(suspended, isFalse);
    rests.complete();
    await left;
  });
}
