// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:ui' show channelBuffers;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/platform/background.dart';

void main() {
  const channel = MethodChannel('org.usir.app/background');
  const codec = StandardMethodCodec();
  final binding = TestWidgetsFlutterBinding.ensureInitialized();

  tearDown(() {
    channel.setMethodCallHandler(null);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
  });

  /// What BackgroundChannel.swift does when the app has left the screen, or
  /// when its time there is nearly up. Answers when it would tell the system.
  Future<void> leave([String method = 'rest']) async {
    binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    final answer = Completer<ByteData?>();
    await binding.defaultBinaryMessenger.handlePlatformMessage(
      channel.name,
      codec.encodeMethodCall(MethodCall(method)),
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

  test('when the time is nearly up the core library does not wait', () async {
    final core = MockUsirApp()..rest = () => Completer<void>().future;
    addTearDown(core.dispose);
    final rests = Completer<void>();
    core.restNow = () => rests.future;
    restBeforeSuspension(core);

    unawaited(leave());
    var suspended = false;
    final left = leave('restAtOnce').then((_) => suspended = true);
    await pumpEventQueue();
    expect(suspended, isFalse);
    rests.complete();
    await left;
  });

  test(
    'who is back before the core library was open stays connected',
    () async {
      final core = MockUsirApp()..rest = () => fail('the app is on the screen');
      addTearDown(core.dispose);
      // Flutter keeps the call for the handler.
      final rest = codec.encodeMethodCall(const MethodCall('rest'));
      final answer = Completer<ByteData?>();
      channelBuffers.push(channel.name, rest, answer.complete);

      restBeforeSuspension(core);
      codec.decodeEnvelope((await answer.future)!);
      expect(core.foreground, isTrue);
    },
  );
}
