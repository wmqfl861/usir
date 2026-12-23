// SPDX-License-Identifier: AGPL-3.0-only

// What is in the conversations of the demo data, and one that is long enough
// to measure how the list scrolls.

import 'dart:async';
import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:clock/clock.dart';

import '../generated/api/chats.dart' show MessagePath;
import '../generated/api/conversation.dart';
import '../generated/api/task.dart';
import '../mock/mock_conversation.dart';
import 'demo_people.dart';

/// A private chat of [length] messages and notes, up to now: texts of every
/// length, pictures, voice messages, files and quotes, about sixty a day.
/// The same ones every time.
MockConversation demoLongConversation({int length = 10000}) {
  final random = Random(1);
  final items = <TimelineItem>[];
  final pictures = <String>[];
  // Backwards from now, so that the days end where they should.
  final times = <int>[];
  var time = clock.now().millisecondsSinceEpoch;
  for (var index = 0; index < length; index++) {
    times.add(time);
    time -= switch (random.nextInt(60)) {
      0 => const Duration(hours: 9),
      < 6 => Duration(minutes: 20 + random.nextInt(120)),
      _ => Duration(seconds: 5 + random.nextInt(240)),
    }.inMilliseconds;
  }
  MessageView? last;
  var mine = false;
  for (var index = 0; index < length; index++) {
    final at = times[length - 1 - index];
    final id = 'long-$index';
    if (random.nextInt(100) == 0) {
      items.add(
        TimelineItem.note(
          id: id,
          atMs: at,
          note: random.nextBool()
              ? const TimelineNote.peerConfirmed()
              : const TimelineNote.encrypted(),
        ),
      );
      continue;
    }
    if (random.nextInt(5) < 2) mine = !mine;
    final content = _longContent(random);
    if (content is MessageContent_Image) pictures.add(id);
    final sending = mine ? const SendState.delivered() : null;
    final message = MessageView(
      messageId: id,
      outgoing: mine,
      sentAtMs: at,
      content: content,
      quote: last != null && random.nextInt(14) == 0
          ? Quote(messageId: last.messageId, quoted: mockQuoted(last))
          : null,
      mentionsMe: false,
      sending: sending,
      path: MessagePath.values[random.nextInt(MessagePath.values.length)],
      actions: sending != null
          ? mockActions(sending)
          : const [
              MessageAction.quote,
              MessageAction.forward,
              MessageAction.report,
            ],
    );
    items.add(TimelineItem.message(message: message));
    last = message;
  }
  final conversation = DemoConversation('demo-long', items: items);
  for (final id in pictures) {
    conversation.thumbnailBytes[id] = demoPicture;
    conversation.mediaBytes[id] = demoPicture;
  }
  return conversation;
}

MessageContent _longContent(Random random) => switch (random.nextInt(100)) {
  < 8 => demoImage(),
  < 12 => demoVoice(seconds: 1 + random.nextInt(59)),
  < 15 => demoFile(
    '装备清单 ${random.nextInt(90)}.xlsx',
    'application/vnd.ms-excel',
    1000 + random.nextInt(40000000),
  ),
  15 => const MessageContent.recalled(by: RecalledBy.sender),
  final kind => MessageContent.text(
    text: [
      for (
        var left = switch (kind) {
          < 70 => 1,
          < 90 => 2 + random.nextInt(3),
          < 99 => 5 + random.nextInt(8),
          // Longer than a bubble shows.
          _ => 120,
        };
        left > 0;
        left--
      )
        _sentences[random.nextInt(_sentences.length)],
    ].join(' '),
    mentions: const [],
  ),
};

const _sentences = [
  '好',
  '收到。',
  '那就周六早上七点，南门集合。',
  '哈哈哈😂',
  '这次走北坡，风景更好，路也不难走。',
  '我把上次拍的照片整理了一下，晚上发给你。',
  '你到了说一声，我下楼接你。',
  '天气预报说下午有雨，雨衣还是带上吧。',
  '老顾开车，车上还有两个座位。',
  '登山杖左边那根的锁扣有点松，出发之前再拧一次，别走到一半才发现。',
  '不急，你慢慢看。',
  '👍',
  '如果高速堵车，我们就走国道，时间差不多，路上还能停下来吃个饭。',
  '今天谢谢你！🎉',
  'OK',
  'See you tomorrow!',
  'Did you get the tickets?',
  'Row F, right in the middle. The seats are not great, but the sound is.',
  'I am running about ten minutes late, sorry. Please go in without me.',
  'https://usir.example/route/north-ridge',
  'The bridge is closed until Monday, so we have to take the long way round.',
];

/// The content of a message with [demoPicture].
MessageContent demoImage() => MessageContent.image(
  file: AttachmentInfo(
    name: 'IMG_0141.png',
    size: BigInt.from(demoPicture.length),
    mediaType: 'image/png',
    state: const AttachmentState.local(),
  ),
  width: 480,
  height: 360,
);

/// The content of a voice message.
MessageContent demoVoice({required int seconds}) => MessageContent.voice(
  file: AttachmentInfo(
    size: BigInt.from(4000 * seconds),
    mediaType: 'audio/mp4',
    state: const AttachmentState.local(),
  ),
  durationMs: seconds * 1000,
  waveform: Uint8List.fromList([
    for (var bar = 0; bar < 60; bar++)
      (30 + 25 * sin(bar / 3) + 30 * sin(bar * bar / 7).abs()).round(),
  ]),
);

/// A hum of [milliseconds], as the bytes of a WAV file. [loudness] says how
/// loud it is, from 0 to 100, in stretches of the same length.
Uint8List demoHum(int milliseconds, List<int> loudness) {
  const samplesPerSecond = 8000;
  const header = 44;
  final samples = samplesPerSecond * milliseconds ~/ 1000;
  final file = ByteData(header + samples);
  void write(int offset, String text) =>
      file.buffer.asUint8List().setAll(offset, ascii.encode(text));
  write(0, 'RIFF');
  file.setUint32(4, header - 8 + samples, Endian.little);
  write(8, 'WAVEfmt ');
  file
    ..setUint32(16, 16, Endian.little)
    // Samples as they are, for one loudspeaker.
    ..setUint16(20, 1, Endian.little)
    ..setUint16(22, 1, Endian.little)
    ..setUint32(24, samplesPerSecond, Endian.little)
    ..setUint32(28, samplesPerSecond, Endian.little)
    // Each has one byte of eight bits.
    ..setUint16(32, 1, Endian.little)
    ..setUint16(34, 8, Endian.little);
  write(36, 'data');
  file.setUint32(40, samples, Endian.little);
  for (var sample = 0; sample < samples; sample++) {
    final loud = loudness.isEmpty
        ? 50
        : loudness[sample * loudness.length ~/ samples];
    final wave = sin(sample * 2 * pi * 220 / samplesPerSecond);
    file.setUint8(header + sample, 128 + (wave * loud).round());
  }
  return file.buffer.asUint8List();
}

/// The content of a message with a file, which is not on this phone yet
/// unless it is [here].
MessageContent demoFile(
  String name,
  String mediaType,
  int size, {
  bool here = false,
}) => MessageContent.file(
  file: AttachmentInfo(
    name: name,
    size: BigInt.from(size),
    mediaType: mediaType,
    state: here
        ? const AttachmentState.local()
        : const AttachmentState.remote(),
  ),
);

/// The way of a file by [path], or through the server in a channel, and the
/// largest one that goes that way: 100 MB through a server or a relay.
FileRoute demoRoute(MessagePath? path, {bool inChannel = false}) {
  final limited =
      inChannel || path == MessagePath.relayed || path == MessagePath.server;
  return FileRoute(
    path: path,
    maxBytes: limited ? BigInt.from(100 << 20) : null,
  );
}

/// A conversation whose attachments arrive a few seconds after the user asks
/// for them.
class DemoConversation extends MockConversation {
  DemoConversation(
    super.id, {
    super.items,
    super.gaps,
    super.state,
    super.start,
    super.route,
    super.clock,
    ForwardTarget? place,
  }) {
    if (place != null) _places[place] = this;
  }

  /// Where the conversations of the latest demo are, for what the user
  /// forwards from one to another.
  static final Map<ForwardTarget, DemoConversation> _places = {};

  static const _steps = 12;

  /// A picture that the user sends looks like the one of the demo: nothing
  /// here reads files.
  @override
  Future<String> send({required NewMessage message}) async {
    final messageId = await super.send(message: message);
    if (message.content is NewContent_Image) {
      thumbnailBytes[messageId] = mediaBytes[messageId] = demoPicture;
    }
    return messageId;
  }

  /// What the user forwards shows up where it goes to.
  @override
  Future<void> forward({
    required String messageId,
    required ForwardTarget to,
  }) async {
    await super.forward(messageId: messageId, to: to);
    _places[to]?._take(this, message(messageId)!);
  }

  void _take(DemoConversation from, MessageView message) {
    const sending = SendState.sending();
    final messageId = '$id-forwarded-${items.length}';
    if (from.thumbnailBytes[message.messageId] case final picture?) {
      thumbnailBytes[messageId] = mediaBytes[messageId] = picture;
    }
    receive(
      MessageView(
        messageId: messageId,
        outgoing: true,
        sentAtMs: demoTime(Duration.zero),
        content: switch (message.content) {
          // Nobody there is who it mentions here.
          MessageContent_Text(:final text) => MessageContent.text(
            text: text,
            mentions: const [],
          ),
          final file => file,
        },
        mentionsMe: false,
        sending: sending,
        actions: mockActions(sending),
      ),
    );
    onSend?.call(messageId);
  }

  /// A voice message is a hum as loud as its bars are high.
  @override
  Future<Uint8List> media({required String messageId}) async {
    if (message(messageId)?.content case MessageContent_Voice(
      :final durationMs?,
      :final waveform,
    )) {
      mediaBytes[messageId] ??= demoHum(durationMs, waveform);
    }
    return super.media(messageId: messageId);
  }

  @override
  void setSending(String messageId, SendState sending, {MessagePath? path}) {
    super.setSending(messageId, sending, path: path);
    final arrived = sending is SendState_Sent || sending is SendState_Delivered;
    if (arrived && _file(messageId)?.state is AttachmentState_Transferring) {
      finishTransfer(messageId);
    }
  }

  AttachmentInfo? _file(String messageId) =>
      switch (message(messageId)?.content) {
        MessageContent_File(:final file) ||
        MessageContent_Image(:final file) ||
        MessageContent_Voice(:final file) => file,
        _ => null,
      };

  @override
  Future<void> download({required String messageId}) async {
    await super.download(messageId: messageId);
    var step = 0;
    Timer.periodic(const Duration(milliseconds: 250), (timer) {
      final file = _file(messageId);
      // The user stopped it, or it was deleted.
      if (file?.state is! AttachmentState_Transferring) return timer.cancel();
      if (++step == _steps) {
        timer.cancel();
        return finishTransfer(messageId);
      }
      reportTransfer(
        messageId,
        TaskProgress(
          done: file!.size! * BigInt.from(step) ~/ BigInt.from(_steps),
          total: file.size,
          stage: 'download',
        ),
      );
    });
  }
}

/// A picture of a landscape, 480 by 360 pixels, as the bytes of a PNG file.
final Uint8List demoPicture = base64Decode(_demoPicture);
const _demoPicture =
    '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'
    'AAAElFTkSuQmCC';
