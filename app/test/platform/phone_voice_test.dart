// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/platform/phone_voice.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/voice.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = binding.defaultBinaryMessenger;
  const system = MethodChannel('org.usir.app/voice');
  const events = EventChannel('org.usir.app/voice/events');

  /// What the native side was told, in order.
  final told = <String>[];

  /// What it answers, by the name of the function.
  final answers = <String, FutureOr<Object?> Function()>{};
  late MockStreamHandlerEventSink sink;
  late PhoneVoice voice;

  setUp(() {
    told.clear();
    answers.clear();
    messenger.setMockMethodCallHandler(system, (call) async {
      told.add('${call.method} ${call.arguments}');
      return await answers[call.method]?.call();
    });
    messenger.setMockStreamHandler(
      events,
      MockStreamHandler.inline(onListen: (_, events) => sink = events),
    );
    voice = PhoneVoice();
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(system, null);
    messenger.setMockStreamHandler(events, null);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
  });

  void leave() => [
    AppLifecycleState.inactive,
    AppLifecycleState.hidden,
  ].forEach(binding.handleAppLifecycleStateChanged);

  void say(int id, Map<String, Object?> what) =>
      sink.success({...what, 'id': id});

  void play(int id, String state, {int position = 0, int? length = 3200}) =>
      say(id, {'state': state, 'position': position, 'length': length});

  /// Lets what has been said arrive.
  Future<void> settle() => pumpEventQueue();

  Matcher fails(String code, ErrorKind kind) => throwsA(
    isA<UsirError>()
        .having((e) => e.code, 'code', code)
        .having((e) => e.kind, 'kind', kind),
  );

  group('the microphone', () {
    test('is for the user to allow', () async {
      for (final MapEntry(:key, :value) in {
        'allowed': MicrophoneAccess.allowed,
        'notAllowed': MicrophoneAccess.notAllowed,
        'missing': MicrophoneAccess.missing,
      }.entries) {
        answers['askForMicrophone'] = () => key;
        expect(await voice.askForMicrophone(), value);
      }
    });

    test('says how loud it is until the recording ends', () async {
      // The first values can be there before the answer is.
      answers['record'] = () {
        say(1, {'loudness': 7});
        return null;
      };
      answers['stop'] = () => 240;
      final recorder = await voice.record(to: '/cache/1');
      expect(told, ['record {id: 1, to: /cache/1}']);
      final heard = recorder.loudness.toList();
      say(1, {'loudness': 80});
      final length = recorder.stop();
      say(1, {'loudness': 40});
      say(1, {'ended': true});
      expect(await length, const Duration(milliseconds: 240));
      expect(await heard, [7, 80, 40]);
      expect(told.skip(1), ['stop 1']);
    });

    test('gives what there is when the phone ends the recording', () async {
      answers['stop'] = () => 100;
      final recorder = await voice.record(to: '/cache/1');
      say(1, {'loudness': 80});
      say(1, {'ended': true});
      expect(await recorder.loudness.toList(), [80]);
      expect(await recorder.stop(), const Duration(milliseconds: 100));
    });

    test('is off when the user leaves the app', () async {
      answers['stop'] = () => 1500;
      final recorder = await voice.record(to: '/cache/1');
      leave();
      await settle();
      expect(told.skip(1), ['stop 1']);
      // The page wants it, too: nothing is asked twice.
      expect(await recorder.stop(), const Duration(milliseconds: 1500));
      expect(told, hasLength(2));
    });

    test('says why it does not record', () async {
      for (final (code, kind) in [
        (SystemErrorCodes.microphoneBusy, ErrorKind.unavailable),
        ('USIR_ARCHIVE_STORAGE_FULL', ErrorKind.conflict),
        ('USIR_APP_FILE_NOT_WRITTEN', ErrorKind.internal),
      ]) {
        answers['record'] = () => throw PlatformException(code: code);
        await expectLater(voice.record(to: '/cache/1'), fails(code, kind));
      }
      told.clear();
      leave();
      await settle();
      expect(told, isEmpty, reason: 'there is nothing to end');
    });

    test('says that the file is of no use', () async {
      const code = 'USIR_APP_FILE_NOT_WRITTEN';
      answers['stop'] = () => throw PlatformException(code: code);
      final recorder = await voice.record(to: '/cache/1');
      // Also when nobody has asked yet.
      leave();
      await settle();
      await expectLater(recorder.stop(), fails(code, ErrorKind.internal));
    });
  });

  group('a voice message', () {
    VoicePlayer open() {
      final player = voice.open(Uint8List.fromList([1, 2]));
      addTearDown(player.close);
      return player;
    }

    test('plays as soon as it can', () async {
      final player = open();
      expect(player.state.value, VoicePlayerState.preparing);
      expect(player.length, isNull);
      await settle();
      expect(told, ['open {id: 1, sound: [1, 2], plays: true}']);

      play(1, 'playing', position: 100);
      await settle();
      expect(player.state.value, VoicePlayerState.playing);
      expect(player.position.value, const Duration(milliseconds: 100));
      expect(player.length, const Duration(milliseconds: 3200));

      player.pause();
      play(1, 'paused', position: 150);
      await settle();
      expect(player.state.value, VoicePlayerState.paused);
      player.play();
      play(1, 'playing', position: 150);
      play(1, 'ended', position: 3200);
      await settle();
      expect(player.state.value, VoicePlayerState.ended);
      expect(player.position.value, player.length);
      expect(told.skip(1), ['pause 1', 'play 1']);
    });

    test('can be one that this phone cannot play', () async {
      final player = open();
      play(1, 'failed', length: null);
      await settle();
      expect(player.state.value, VoicePlayerState.failed);
      expect(player.length, isNull);
    });

    test('knows how long it is by the time that it says it plays', () async {
      final player = open();
      Duration? known;
      player.state.addListener(() => known = player.length);
      play(1, 'playing');
      await settle();
      expect(known, const Duration(milliseconds: 3200));
    });

    test('hears nothing more once it is closed', () async {
      voice.open(Uint8List(0)).close();
      final player = open();
      play(1, 'playing', position: 100);
      play(2, 'playing', position: 200);
      await settle();
      expect(player.position.value, const Duration(milliseconds: 200));
      expect(told, contains('close 1'));
    });

    test('is quiet when the user leaves the app', () async {
      open();
      leave();
      // The next one, when the first one was about to end.
      open();
      await settle();
      expect(told.skip(1), [
        'pause 1',
        'open {id: 2, sound: [1, 2], plays: false}',
      ]);
    });
  });
}
