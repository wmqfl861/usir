// SPDX-License-Identifier: AGPL-3.0-only

// Voice messages in a conversation: recording and playing them.
@TestOn('linux')
library;

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/voice_playback.dart';
import 'package:usir_app/features/conversation/waveform.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/voice.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart' show agree, refuse;
import 'conversations.dart';

/// How loud a person speaks, tenth by tenth.
int _speech(int tenth) =>
    (45 + 30 * math.sin(tenth / 3) + 20 * math.sin(tenth * 1.7)).round().clamp(
      0,
      100,
    );

final _waveform = Uint8List.fromList([for (var i = 0; i < 60; i++) _speech(i)]);

MessageContent _voice({
  AttachmentState state = const AttachmentState.local(),
  int? milliseconds = 12000,
}) => MessageContent.voice(
  file: AttachmentInfo(state: state),
  durationMs: milliseconds,
  waveform: _waveform,
);

final _hold = key('input.hold');

/// The voice of a message, which plays when the user taps it.
Finder _heard(String messageId) =>
    find.descendant(of: bubble(messageId), matching: key('message.voice'));

FakeRecorder _recorder(WidgetTester tester) => systemOf(tester).recorder!;

/// Has a bar to speak in place of the field.
Future<void> _wantToSpeak(WidgetTester tester) =>
    tapOn(tester, key('input.voice'));

/// Holds the bar down and speaks for [time].
Future<TestGesture> _speak(WidgetTester tester, Duration time) async {
  final finger = await tester.startGesture(tester.getCenter(_hold));
  await tester.pump();
  _recorder(tester).hear(time, loudness: _speech);
  await tester.pump();
  return finger;
}

Widget _chat() => conversationPage(SendingConversation(items: chatter(5)));

Future<SendingConversation> _open(WidgetTester tester) async {
  final conversation = SendingConversation(items: chatter(40));
  await pumpPage(tester, conversationPage(conversation));
  return conversation;
}

/// The files that the app has in its cache.
Iterable<String> _files(WidgetTester tester) => systemOf(tester).written.keys;

const _busy = UsirError(
  kind: ErrorKind.internal,
  code: SystemErrorCodes.microphoneBusy,
  message: 'another app has it (test)',
);

const _remote = AttachmentState.remote();

Duration _seconds(int count) => Duration(seconds: count);

/// What the voice message [messageId] sounds like.
Uint8List _sound(String messageId) =>
    Uint8List.fromList([1, 2, ...messageId.codeUnits]);

/// The page of a conversation with [messages]. The user hears each as
/// [_sound] says.
Future<SendingConversation> _listen(
  WidgetTester tester,
  List<MessageView> messages,
) async {
  final conversation = SendingConversation(items: [...messages.map(item)]);
  for (final message in messages) {
    conversation.mediaBytes[message.messageId] = _sound(message.messageId);
  }
  await pumpPage(tester, conversationPage(conversation));
  return conversation;
}

AttachmentState _stateOf(MockConversation conversation, String messageId) =>
    (conversation.message(messageId)!.content as MessageContent_Voice)
        .file
        .state;

void main() {
  setUpGoldens();

  pageGolden('voice_ready', page: _chat, act: _wantToSpeak);

  pageGolden(
    'voice_held',
    page: _chat,
    act: (tester) async {
      await _wantToSpeak(tester);
      await _speak(tester, const Duration(seconds: 7));
    },
  );

  pageGolden(
    'voice_away',
    page: _chat,
    act: (tester) async {
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 52));
      await finger.moveBy(const Offset(0, -100));
    },
  );

  pageGolden(
    'voice_asked',
    page: _chat,
    act: (tester) async {
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(milliseconds: 300));
      await finger.up();
      _recorder(tester).hear(const Duration(seconds: 9), loudness: _speech);
    },
  );

  pageGolden(
    'voice_messages',
    core: appIn,
    size: const Size(360, 900),
    page: () => conversationPage(
      SendingConversation(
        items: [
          item(incoming('rest', '', content: _voice(milliseconds: 58000))),
          item(incoming('plays', '', content: _voice())),
          item(
            incoming(
              'comes',
              '',
              content: _voice(
                state: const AttachmentState.transferring(),
                milliseconds: 3000,
              ),
            ),
          ),
          item(
            incoming(
              'waits',
              '',
              content: _voice(state: const AttachmentState.paused()),
            ),
          ),
          item(
            incoming(
              'failed',
              '',
              content: _voice(
                state: const AttachmentState.failed(error: offline),
              ),
            ),
          ),
          item(
            incoming(
              'gone',
              '',
              content: _voice(state: const AttachmentState.gone()),
            ),
          ),
          item(outgoing('mine', '', content: _voice(milliseconds: 7400))),
        ],
      )..mediaBytes['plays'] = Uint8List(3),
    ),
    act: (tester) async {
      await tapAbove(tester, _heard('plays'));
      systemOf(tester).player!.position.value = const Duration(seconds: 5);
    },
  );

  group('the microphone', () {
    testWidgets('is asked for when the user wants to speak', (tester) async {
      await _open(tester);
      await tester.enterText(find.byType(TextField), 'not yet');
      expect(systemOf(tester).microphoneAsked, 0);

      await _wantToSpeak(tester);
      expect(systemOf(tester).microphoneAsked, 1);
      expect(_hold, findsOneWidget);
      expect(find.byType(TextField), findsNothing);
      expect(tester.testTextInput.isVisible, isFalse);
      // What is written goes later.
      expect(key('input.send'), findsNothing);

      await tapOn(tester, key('input.voice'));
      expect(_hold, findsNothing);
      expect(find.text('not yet'), findsOneWidget);
      expect(tester.testTextInput.isVisible, isTrue);
    });

    testWidgets('that the user does not allow is a way to the settings', (
      tester,
    ) async {
      await _open(tester);
      final system = systemOf(tester)..microphone = MicrophoneAccess.notAllowed;
      await _wantToSpeak(tester);
      await tapOn(tester, refuse);
      expect(system.appSettingsOpened, 0);
      expect(_hold, findsNothing);

      await _wantToSpeak(tester);
      await tapOn(tester, agree);
      expect(system.appSettingsOpened, 1);
      expect(_hold, findsNothing);

      system.hasAppSettings = false;
      await _wantToSpeak(tester);
      await tapOn(tester, agree);
      expect(find.byType(SnackBar), findsOneWidget);
    });

    testWidgets('may be missing', (tester) async {
      await _open(tester);
      systemOf(tester).microphone = MicrophoneAccess.missing;
      await _wantToSpeak(tester);
      await tapOn(tester, key('dialog.ok'));
      expect(_hold, findsNothing);
    });

    testWidgets('may be in use', (tester) async {
      await _open(tester);
      await _wantToSpeak(tester);
      systemOf(tester).recordError = _busy;
      final finger = await tester.startGesture(tester.getCenter(_hold));
      await settle(tester);
      expect(find.textContaining('麦克风打不开'), findsOneWidget);
      expect(key('voice.heard'), findsNothing);
      await finger.up();
      expect(_files(tester), isEmpty);

      await tapOn(tester, key('conversation.closeError'));
      expect(find.textContaining('麦克风打不开'), findsNothing);
      systemOf(tester).recordError = null;
      await _speak(tester, const Duration(seconds: 2));
      expect(key('voice.heard'), findsOneWidget);
    });

    testWidgets('may not be used any more', (tester) async {
      await _open(tester);
      await _wantToSpeak(tester);
      systemOf(tester)
        ..microphone = MicrophoneAccess.notAllowed
        ..recordError = _busy;
      await tapOn(tester, _hold);
      await settle(tester);
      expect(key('dialog.confirm'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(find.byType(TextField), findsOneWidget);
      expect(find.byType(NoticeCard), findsNothing);
    });
  });

  group('holding the bar', () {
    testWidgets('records until the user lets go, and sends that', (
      tester,
    ) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 7));
      expect(find.text('0:07'), findsOneWidget);
      expect(find.text('松开发送，上滑取消'), findsOneWidget);
      expect(systemOf(tester).screenStaysOn, isTrue);
      final path = _recorder(tester).path;

      await finger.up();
      await settle(tester);
      expect(systemOf(tester).recorder, isNull);
      expect(systemOf(tester).screenStaysOn, isFalse);
      expect(key('voice.heard'), findsNothing);
      final voice = conversation.sent.single.content as NewContent_Voice;
      expect(voice.path, path);
      expect(voice.durationMs, 7000);
      expect(voice.waveform, [for (var i = 0; i < 70; i++) _speech(i)]);
      // It is the core library's now.
      expect(_files(tester), [path]);
      // At the end of the messages, and the user can go on.
      expect(key('message.voice'), findsOneWidget);
      expect(_hold, findsOneWidget);
    });

    testWidgets('and sliding up sends nothing', (tester) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 7));
      await finger.moveBy(const Offset(0, -90));
      await tester.pump();
      expect(find.text('松开取消'), findsOneWidget);

      await finger.up();
      await settle(tester);
      expect(systemOf(tester).recorder, isNull);
      expect(conversation.sent, isEmpty);
      expect(_files(tester), isEmpty);
      expect(key('voice.heard'), findsNothing);
    });

    testWidgets('keeps everything else from being tapped', (tester) async {
      await _open(tester);
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 7));
      await tester.tapAt(tester.getCenter(key('input.voice')));
      await tester.tapAt(tester.getCenter(find.byType(BackButton)));
      await settle(tester);
      expect(key('voice.heard'), findsOneWidget);
      await finger.moveBy(const Offset(0, -90));
      await finger.up();
      await settle(tester);
      await tapOn(tester, key('input.voice'));
      expect(_hold, findsNothing);
    });

    testWidgets('and sliding back down sends it after all', (tester) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 7));
      await finger.moveBy(const Offset(0, -90));
      await finger.moveBy(const Offset(40, 80));
      await tester.pump();
      expect(find.text('松开取消'), findsNothing);
      await finger.up();
      await settle(tester);
      expect(conversation.sent, hasLength(1));
    });

    testWidgets('ends by itself after a minute', (tester) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 50));
      expect(find.textContaining('还能说 10 秒'), findsOneWidget);
      _recorder(tester).hear(const Duration(milliseconds: 9900));
      await tester.pump();
      expect(find.textContaining('还能说 1 秒'), findsOneWidget);
      _recorder(tester).hear(const Duration(seconds: 3));
      await tester.pump();
      expect(find.textContaining('录满 60 秒了'), findsOneWidget);
      expect(systemOf(tester).recorder, isNull);
      expect(conversation.sent, isEmpty);

      await finger.up();
      await settle(tester);
      final voice = conversation.sent.single.content as NewContent_Voice;
      expect(voice.durationMs, 60000);
      expect(voice.waveform, hasLength(100));
    });

    testWidgets('that the phone breaks off leaves it to the user', (
      tester,
    ) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 5));
      _recorder(tester).breakOff();
      await settle(tester);
      expect(find.text('录音断了，前面录的还在'), findsOneWidget);
      await finger.up();
      await settle(tester);
      expect(conversation.sent, isEmpty);

      await tapOn(tester, key('voice.send'));
      await settle(tester);
      expect(
        conversation.sent.single.content,
        isA<NewContent_Voice>().having((v) => v.durationMs, 'length', 5000),
      );
      expect(key('voice.send'), findsNothing);
    });

    testWidgets('that something else takes over goes on without the finger', (
      tester,
    ) async {
      await _open(tester);
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 5));
      await finger.cancel();
      await settle(tester);
      expect(systemOf(tester).recorder, isNotNull);
      await tapOn(tester, key('voice.discard'));
      expect(systemOf(tester).recorder, isNull);
      expect(_files(tester), isEmpty);
    });

    testWidgets('that does not go keeps what the user said', (tester) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 5));
      conversation.current = closed(const NoSendReason.mutedAll());
      await finger.up();
      await settle(tester);
      expect(find.byType(NoticeCard), findsOneWidget);
      expect(find.text('0:05'), findsOneWidget);
      expect(_files(tester), hasLength(1));

      conversation.current = MockConversation.openState;
      await tapOn(tester, key('voice.send'));
      await settle(tester);
      expect(conversation.sent, hasLength(1));
      expect(key('voice.send'), findsNothing);
      expect(_files(tester), hasLength(1));
    });

    testWidgets('answers the quoted message', (tester) async {
      final conversation = await _open(tester);
      await tester.longPress(bubble('40'));
      await settle(tester);
      await tapOn(tester, find.byIcon(Icons.format_quote));
      await _wantToSpeak(tester);
      final finger = await _speak(tester, const Duration(seconds: 5));
      await finger.up();
      await settle(tester);
      expect(conversation.sent.single.replyTo, '40');
      expect(key('input.cancelReply'), findsNothing);
    });

    testWidgets('ends when the page goes, and leaves nothing', (tester) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      final system = systemOf(tester);
      await _speak(tester, const Duration(seconds: 5));
      Navigator.of(tester.element(_hold)).pop();
      await settle(tester);
      expect(_hold, findsNothing);
      expect(system.recorder, isNull);
      expect(system.written, isEmpty);
      expect(system.screenStaysOn, isFalse);
      expect(conversation.sent, isEmpty);
    });

    testWidgets('that fails after the page has gone leaves nothing', (
      tester,
    ) async {
      final conversation = await _open(tester);
      conversation.taking = Completer();
      await _wantToSpeak(tester);
      final system = systemOf(tester);
      final finger = await _speak(tester, const Duration(seconds: 5));
      await finger.up();
      await tester.pump();
      Navigator.of(tester.element(_hold)).pop();
      await settle(tester);
      expect(system.written, hasLength(1));
      conversation.taking!.completeError(offline);
      await settle(tester);
      expect(system.written, isEmpty);
    });
  });

  group('a short tap', () {
    testWidgets('goes on recording, and the user sends it', (tester) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      await tapOn(tester, _hold);
      expect(find.text('正在录音'), findsOneWidget);
      expect(systemOf(tester).screenStaysOn, isTrue);
      expect(canTap(tester, key('voice.send')), isFalse);
      _recorder(tester).hear(const Duration(seconds: 3));
      await tester.pump();
      expect(find.text('0:03'), findsOneWidget);
      await tapOn(tester, key('voice.send'));
      await settle(tester);
      expect(
        conversation.sent.single.content,
        isA<NewContent_Voice>().having((v) => v.durationMs, 'length', 3000),
      );
      expect(key('voice.send'), findsNothing);
      expect(systemOf(tester).screenStaysOn, isFalse);
    });

    testWidgets('or throws it away, with the back button too', (tester) async {
      final conversation = await _open(tester);
      await _wantToSpeak(tester);
      for (final leave in [
        () => tapOn(tester, key('voice.discard')),
        () => tester.binding.handlePopRoute(),
      ]) {
        await tapOn(tester, _hold);
        _recorder(tester).hear(const Duration(seconds: 3));
        await tester.pump();
        await leave();
        await settle(tester);
        expect(key('voice.discard'), findsNothing);
        expect(_hold, findsOneWidget);
        expect(systemOf(tester).recorder, isNull);
        expect(_files(tester), isEmpty);
      }
      expect(conversation.sent, isEmpty);
    });

    testWidgets('is all that a screen reader can do', (tester) async {
      final semantics = tester.ensureSemantics();
      await _open(tester);
      await _wantToSpeak(tester);
      final bar = tester.getSemantics(find.bySemanticsLabel('录语音'));
      tester.binding.performSemanticsAction(
        SemanticsActionEvent(
          type: SemanticsAction.tap,
          viewId: tester.view.viewId,
          nodeId: bar.id,
        ),
      );
      await settle(tester);
      expect(find.text('正在录音'), findsOneWidget);
      await tapOn(tester, key('voice.discard'));
      semantics.dispose();
    });

    testWidgets('that the phone breaks off is still there', (tester) async {
      final semantics = tester.ensureSemantics();
      Matcher spoken(bool isLiveRegion) =>
          isSemantics(isLiveRegion: isLiveRegion);
      await _open(tester);
      await _wantToSpeak(tester);
      await tapOn(tester, _hold);
      _recorder(tester).hear(const Duration(seconds: 3));
      await tester.pump();
      // The microphone hears what a screen reader says.
      expect(tester.getSemantics(find.text('正在录音')), spoken(false));
      _recorder(tester).breakOff();
      await tester.pump();
      expect(tester.getSemantics(find.text('录音断了，前面录的还在')), spoken(true));
      expect(canTap(tester, key('voice.send')), isTrue);
      semantics.dispose();
    });
  });

  group('while the microphone starts', () {
    late Completer<void> start;

    Future<TestGesture> press(WidgetTester tester) async {
      await _open(tester);
      await _wantToSpeak(tester);
      systemOf(tester).microphoneStart = start = Completer();
      final finger = await tester.startGesture(tester.getCenter(_hold));
      await tester.pump();
      return finger;
    }

    testWidgets('a short tap waits for it', (tester) async {
      final finger = await press(tester);
      await finger.up();
      await tester.pump();
      expect(key('voice.heard'), findsOneWidget);
      start.complete();
      await settle(tester);
      expect(key('voice.heard'), findsNothing);
      expect(find.text('正在录音'), findsOneWidget);
    });

    testWidgets('sliding up leaves nothing', (tester) async {
      final finger = await press(tester);
      await finger.moveBy(const Offset(0, -90));
      await finger.up();
      await settle(tester);
      expect(key('voice.heard'), findsNothing);
      // It has not started yet, so there is no second one.
      await tapOn(tester, _hold);
      expect(key('voice.heard'), findsNothing);

      start.complete();
      await settle(tester);
      expect(systemOf(tester).recorder, isNull);
      expect(_files(tester), isEmpty);
      await tapOn(tester, _hold);
      expect(find.text('正在录音'), findsOneWidget);
    });

    testWidgets('leaving the page leaves nothing', (tester) async {
      await press(tester);
      final system = systemOf(tester);
      Navigator.of(tester.element(_hold)).pop();
      await settle(tester);
      start.complete();
      await settle(tester);
      expect(system.recorder, isNull);
      expect(system.written, isEmpty);
    });
  });

  group('a voice message', () {
    testWidgets('plays and pauses, and shows how far it is', (tester) async {
      await _listen(tester, [incoming('a', '', content: _voice())]);
      expect(find.text('0:12'), findsOneWidget);

      await tapOn(tester, _heard('a'));
      final player = systemOf(tester).player!;
      expect(player.sound, _sound('a'));
      expect(player.state.value, VoicePlayerState.playing);
      expect(systemOf(tester).screenStaysOn, isTrue);
      player.position.value = const Duration(milliseconds: 5900);
      await tester.pump();
      expect(find.text('0:05'), findsOneWidget);
      expect(find.byIcon(Icons.pause), findsOneWidget);

      await tapOn(tester, _heard('a'));
      expect(player.state.value, VoicePlayerState.paused);
      expect(systemOf(tester).screenStaysOn, isFalse);
      expect(find.text('0:05'), findsOneWidget);
      expect(find.byIcon(Icons.pause), findsNothing);

      await tapOn(tester, _heard('a'));
      expect(player.state.value, VoicePlayerState.playing);
      player.end();
      await settle(tester);
      expect(systemOf(tester).player, isNull);
      expect(find.text('0:12'), findsOneWidget);
      expect(find.byIcon(Icons.play_arrow), findsOneWidget);
      expect(systemOf(tester).screenStaysOn, isFalse);
    });

    testWidgets('is as long as it really is', (tester) async {
      await _listen(tester, [
        incoming('a', '', content: _voice(milliseconds: null)),
      ]);
      expect(find.text('–:––'), findsOneWidget);
      await tapOn(tester, _heard('a'));
      final player = systemOf(tester).player!..length = _seconds(20);
      player.position.value = _seconds(5);
      await tester.pump();
      expect(
        tester
            .widget<Waveform>(
              find.descendant(of: _heard('a'), matching: find.byType(Waveform)),
            )
            .part,
        0.25,
      );
    });

    testWidgets('is the only one that plays', (tester) async {
      await _listen(tester, [
        incoming('a', '', content: _voice()),
        incoming('b', '', content: _voice()),
      ]);
      await tapOn(tester, _heard('a'));
      await tapOn(tester, _heard('b'));
      expect(systemOf(tester).player!.sound, _sound('b'));
      expect(find.byIcon(Icons.pause), findsOneWidget);
    });

    testWidgets('pauses while the user records one', (tester) async {
      await _listen(tester, [incoming('a', '', content: _voice())]);
      await tapOn(tester, _heard('a'));
      await _wantToSpeak(tester);
      final finger = await _speak(tester, _seconds(5));
      expect(systemOf(tester).player!.state.value, VoicePlayerState.paused);
      await finger.moveBy(const Offset(0, -90));
      await finger.up();
      await settle(tester);
      await tapOn(tester, _heard('a'));
      expect(systemOf(tester).player!.state.value, VoicePlayerState.playing);
    });

    testWidgets('that is not here comes first', (tester) async {
      final conversation = await _listen(tester, [
        incoming('a', '', content: _voice(state: _remote)),
      ]);
      await tapOn(tester, _heard('a'));
      expect(systemOf(tester).player, isNull);
      expect(find.byType(CircularProgressIndicator), findsOneWidget);
      expect(_stateOf(conversation, 'a'), isA<AttachmentState_Transferring>());

      conversation.finishTransfer('a');
      await settle(tester);
      expect(systemOf(tester).player!.sound, _sound('a'));
      expect(find.byType(CircularProgressIndicator), findsNothing);
    });

    testWidgets('that takes long does not start to speak suddenly', (
      tester,
    ) async {
      final conversation = await _listen(tester, [
        incoming('a', '', content: _voice(state: _remote)),
      ]);
      await tapOn(tester, _heard('a'));
      await tester.pump(VoicePlayback.patience);
      conversation.finishTransfer('a');
      await settle(tester);
      expect(systemOf(tester).player, isNull);
      expect(find.byIcon(Icons.play_arrow), findsOneWidget);
      await tapOn(tester, _heard('a'));
      expect(systemOf(tester).player, isNotNull);
    });

    testWidgets('that the user taps again waits longer', (tester) async {
      final conversation = await _listen(tester, [
        incoming('a', '', content: _voice(state: _remote)),
      ]);
      await tapOn(tester, _heard('a'));
      await tester.pump(const Duration(seconds: 6));
      await tapOn(tester, _heard('a'));
      await tester.pump(const Duration(seconds: 6));
      conversation.finishTransfer('a');
      await settle(tester);
      expect(systemOf(tester).player, isNotNull);
    });

    testWidgets('that does not come says so, and can be tried again', (
      tester,
    ) async {
      final conversation = await _listen(tester, [
        incoming('a', '', content: _voice(state: _remote)),
      ]);
      await tapOn(tester, _heard('a'));
      conversation.finishTransfer('a', MockErrors.storageFull);
      await settle(tester);
      expect(find.text('没有下载成功，手机的空间不够了'), findsOneWidget);
      await tapOn(tester, _heard('a'));
      conversation.finishTransfer('a', offline);
      await settle(tester);
      expect(find.text('没有下载成功'), findsOneWidget);
      expect(find.byIcon(Icons.play_arrow), findsOneWidget);

      await tapOn(tester, _heard('a'));
      expect(find.text('没有下载成功'), findsNothing);
      expect(find.byType(CircularProgressIndicator), findsOneWidget);
      conversation.finishTransfer('a');
      await settle(tester);
      expect(systemOf(tester).player, isNotNull);
    });

    testWidgets('that waits for the other phone goes on when asked', (
      tester,
    ) async {
      final conversation = await _listen(tester, [
        incoming(
          'a',
          '',
          content: _voice(state: const AttachmentState.paused()),
        ),
      ]);
      expect(find.text('已暂停，对方打开 App 以后自动继续'), findsOneWidget);
      conversation.current = closed(const NoSendReason.peerBlocked());
      await settle(tester);
      expect(find.text('已暂停，取消拉黑以后自动继续'), findsOneWidget);
      conversation.current = MockConversation.openState;
      await settle(tester);
      await tapOn(tester, _heard('a'));
      expect(_stateOf(conversation, 'a'), isA<AttachmentState_Transferring>());
      conversation.finishTransfer('a');
      await settle(tester);
      expect(systemOf(tester).player, isNotNull);
    });

    testWidgets('that is gone cannot be tapped', (tester) async {
      final gone = _voice(state: const AttachmentState.gone());
      await _listen(tester, [
        incoming('a', '', content: gone),
        outgoing('b', '', content: gone),
      ]);
      expect(find.text('语音已经不在了'), findsNWidgets(2));
      for (final id in ['a', 'b']) {
        expect(tester.widget<InkWell>(_heard(id)).onTap, isNull);
      }
    });

    testWidgets('that cannot be read says why', (tester) async {
      final conversation = await _listen(tester, [
        incoming('a', '', content: _voice()),
      ]);
      conversation.mediaBytes.clear();
      await tapOn(tester, _heard('a'));
      await settle(tester);
      expect(key('conversation.closeError'), findsOneWidget);
      expect(find.byIcon(Icons.play_arrow), findsOneWidget);
    });

    testWidgets('that the phone cannot play says so', (tester) async {
      await _listen(tester, [incoming('a', '', content: _voice())]);
      systemOf(tester).playsLater = true;
      await tapOn(tester, _heard('a'));
      expect(find.byType(CircularProgressIndicator), findsOneWidget);
      systemOf(tester).player!.state.value = VoicePlayerState.failed;
      await tester.pump();
      expect(find.text('这条语音放不出来'), findsOneWidget);

      systemOf(tester).playsLater = false;
      await tapOn(tester, _heard('a'));
      expect(find.text('这条语音放不出来'), findsNothing);
      expect(find.byIcon(Icons.pause), findsOneWidget);
    });

    testWidgets('leads to the next one', (tester) async {
      final conversation = await _listen(tester, [
        incoming('a', '', content: _voice()),
        incoming('b', '', content: _voice(state: _remote)),
        incoming('c', '', content: _voice()),
        incoming('d', 'a text'),
        incoming('e', '', content: _voice()),
      ]);
      await tapOn(tester, _heard('a'));
      systemOf(tester).player!.end();
      await settle(tester);
      expect(systemOf(tester).player, isNull);
      conversation.finishTransfer('b');
      await settle(tester);
      expect(systemOf(tester).player!.sound, _sound('b'));
      systemOf(tester).player!.end();
      await settle(tester);
      expect(systemOf(tester).player!.sound, _sound('c'));
      systemOf(tester).player!.end();
      await settle(tester);
      expect(systemOf(tester).player, isNull);
    });

    testWidgets('of the user plays before it has left, and alone', (
      tester,
    ) async {
      await _listen(tester, [
        outgoing(
          'a',
          '',
          content: _voice(state: const AttachmentState.transferring()),
          sending: const SendState.sending(),
        ),
        outgoing('b', '', content: _voice()),
      ]);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      await tapOn(tester, _heard('a'));
      expect(systemOf(tester).player!.sound, _sound('a'));
      systemOf(tester).player!.end();
      await settle(tester);
      expect(systemOf(tester).player, isNull);
    });

    testWidgets('of the user from before this phone comes first', (
      tester,
    ) async {
      final conversation = await _listen(tester, [
        outgoing('a', '', content: _voice(state: _remote)),
      ]);
      await tapOn(tester, _heard('a'));
      expect(find.byType(CircularProgressIndicator), findsOneWidget);
      conversation.finishTransfer('a');
      await settle(tester);
      expect(systemOf(tester).player!.sound, _sound('a'));
    });

    testWidgets('that is recalled stops', (tester) async {
      final conversation = await _listen(tester, [
        incoming('a', '', content: _voice()),
      ]);
      await tapOn(tester, _heard('a'));
      conversation.changeMessage(
        'a',
        (message) => message.copy(
          content: const MessageContent.recalled(by: RecalledBy.sender),
        ),
      );
      await settle(tester);
      expect(systemOf(tester).player, isNull);
    });

    testWidgets('stops when another one takes its place', (tester) async {
      final conversation = await _listen(tester, [
        incoming(
          'a',
          '',
          content: _voice(),
          unproven: UnprovenReason.oldBackup,
        ),
      ]);
      await tapOn(tester, _heard('a'));
      expect(systemOf(tester).player, isNotNull);
      // Nobody vouched for what the user hears.
      conversation.changeMessage(
        'a',
        (_) => incoming('a', '', content: _voice()),
      );
      await settle(tester);
      expect(systemOf(tester).player, isNull);
      await tapOn(tester, _heard('a'));
      expect(systemOf(tester).player, isNotNull);
    });

    testWidgets('goes on while the user reads somewhere else', (tester) async {
      await _listen(tester, [
        incoming('a', '', content: _voice()),
        for (var i = 0; i < 400; i++) incoming('$i', 'message $i'),
      ]);
      await tapOn(tester, _heard('a'));
      await tapOn(tester, key('conversation.toEnd'));
      await settle(tester);
      expect(bubble('a'), findsNothing);
      expect(systemOf(tester).player!.state.value, VoicePlayerState.playing);
    });

    testWidgets('stops when the user leaves', (tester) async {
      await _listen(tester, [incoming('a', '', content: _voice())]);
      final system = systemOf(tester);
      await tapOn(tester, _heard('a'));
      await goBack(tester);
      await settle(tester);
      expect(system.player, isNull);
      expect(system.screenStaysOn, isFalse);
    });
  });

  group('the bars', () {
    test('are what was measured, or the loudest of each stretch', () {
      expect(Waveform.of(const []), isEmpty);
      expect(Waveform.of(const [0, 50, 100]), [0, 50, 100]);
      expect(Waveform.of(const [-3, 120]), [0, 100]);
      final minute = Waveform.of([for (var i = 0; i < 600; i++) i % 6 * 10]);
      expect(minute, List.filled(100, 50));
      expect(Waveform.of([for (var i = 0; i < 250; i++) i ~/ 3]), [
        for (var i = 0; i < 100; i++) ((i + 1) * 250 ~/ 100 - 1) ~/ 3,
      ]);
    });
  });
}
