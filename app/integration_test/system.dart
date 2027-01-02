// SPDX-License-Identifier: AGPL-3.0-only

// What system_test.dart, on Android, and system_ios_test.dart have in common.

import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/voice.dart';

/// [testWidgets] for what may fail with a [UsirError], which does not say by
/// itself what is wrong, and for what may never end: on a phone a test has no
/// limit of its own.
void phoneTest(String what, Future<void> Function(WidgetTester tester) body) =>
    testWidgets(what, timeout: const Timeout(Duration(minutes: 10)), (
      tester,
    ) async {
      try {
        await body(tester);
      } on UsirError catch (error, trace) {
        final failure = TestFailure('${error.code}: ${error.message}');
        Error.throwWithStackTrace(failure, trace);
      }
    });

/// A PNG file, green all over.
Future<Uint8List> greenPicture() async {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawColor(const ui.Color(0xff00ff00), ui.BlendMode.src);
  final picture = await recorder.endRecording().toImage(300, 600);
  final file = await picture.toByteData(format: ui.ImageByteFormat.png);
  return file!.buffer.asUint8List();
}

/// Records what the microphone hears for three seconds and plays it. The user
/// has let the app use the microphone.
Future<void> recordAndPlay(SystemServices system) async {
  final path = await system.newFile();
  final recorder = await system.recordVoice(to: path);
  final heard = recorder.loudness.toList();
  await wait(3000);
  final length = await recorder.stop();
  final loudness = await heard;
  debugPrint('recorded $length: $loudness');
  // The microphone of an emulator with Android 11 is slow and gives about a
  // third of the sound.
  if (!Platform.operatingSystemVersion.contains(' 11 ')) {
    expect(length, _about(const Duration(seconds: 3)));
    expect(Duration(milliseconds: 100 * loudness.length), _about(length));
  }
  final sound = File(path).readAsBytesSync();
  await system.deleteFile(path);

  final player = system.openVoice(sound);
  await until(player.position, (at) => at > const Duration(milliseconds: 500));
  expect(player.state.value, VoicePlayerState.playing);
  expect(player.length, _about(length));
  // One plays at a time.
  final other = system.openVoice(sound);
  await until(player.state, (state) => state == VoicePlayerState.paused);
  await until(other.state, (state) => state == VoicePlayerState.playing);
  player.play();
  await until(other.state, (state) => state == VoicePlayerState.paused);
  other.close();
  await until(player.state, (state) => state == VoicePlayerState.ended);
  expect(player.position.value, _about(length));
  // Nor does it play while the user speaks.
  player.play();
  await until(player.state, (state) => state == VoicePlayerState.playing);
  final next = await system.recordVoice(to: path);
  await until(player.state, (state) => state == VoicePlayerState.paused);
  await wait(1000);
  await next.stop();
  await system.deleteFile(path);
  player.close();

  final broken = system.openVoice(Uint8List(1000));
  await until(broken.state, (state) => state == VoicePlayerState.failed);
  broken.close();
}

/// Records into the file at [path] until something ends that, which [happen]
/// has happen. What is there by then stays, and this is how long it is.
Future<Duration> recordUntil(
  SystemServices system,
  String path,
  Future<void> Function() happen,
) async {
  final recorder = await system.recordVoice(to: path);
  final heard = recorder.loudness.toList();
  await wait(2000);
  await happen();
  expect(await heard, isNotEmpty);
  final length = await recorder.stop();
  debugPrint('recorded $length until then');
  expect(length, greaterThan(const Duration(milliseconds: 500)));
  return length;
}

/// A connection that the app has with itself, from one address of the phone to
/// another one.
class OwnConnection {
  OwnConnection._(Socket here, this._there) {
    void end([Object? _]) {
      if (!isOver) _end.complete();
    }

    here.listen(
      (bytes) => _heard.value += bytes.length,
      onError: end,
      onDone: end,
    );
    addTearDown(here.destroy);
    addTearDown(_there.destroy);
  }

  static Future<OwnConnection> between(String from, String to) async {
    final server = await ServerSocket.bind(to, 0);
    final there = server.first;
    final here = await Socket.connect(to, server.port, sourceAddress: from);
    return OwnConnection._(here, await there);
  }

  final Socket _there;
  final _heard = ValueNotifier(0);
  final _end = Completer<void>();

  bool get isOver => _end.isCompleted;

  /// Somebody has ended it by now, or does so at once.
  Future<void> ends() => _end.future.timeout(const Duration(seconds: 10));

  Future<void> works() async {
    final before = _heard.value;
    _there.add([1]);
    await until(_heard, (heard) => heard > before);
  }
}

Future<void> wait(int milliseconds) =>
    Future<void>.delayed(Duration(milliseconds: milliseconds));

/// Waits until [value] is as [isSo] has it: 20 seconds, and [longer] for what
/// takes its time.
Future<void> until<T>(
  ValueListenable<T> value,
  bool Function(T) isSo, {
  Duration longer = Duration.zero,
}) async {
  final done = Completer<void>();
  void look() {
    if (isSo(value.value) && !done.isCompleted) done.complete();
  }

  value.addListener(look);
  look();
  await done.future.timeout(
    const Duration(seconds: 20) + longer,
    onTimeout: () => fail('it is still ${value.value}'),
  );
  value.removeListener(look);
}

/// The phone takes some time to begin and to end.
Matcher _about(Duration length) => isA<Duration>().having(
  (it) => it.inMilliseconds,
  'milliseconds',
  closeTo(length.inMilliseconds, 500),
);
