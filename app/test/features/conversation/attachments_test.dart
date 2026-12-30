// SPDX-License-Identifier: AGPL-3.0-only

// Sending pictures and files in a conversation.
@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/anchored_list.dart';
import 'package:usir_app/features/conversation/send_pictures_page.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart' show agree, belowPage, refuse;
import '../../support/pictures.dart';
import 'conversations.dart';

extension on SendingConversation {
  /// The pictures that were sent: which copy, and whether the original.
  List<(String, bool)> get pictures => [
    for (final message in sent)
      if (message.content case NewContent_Image(:final path, :final original))
        (path, original),
  ];
}

const _megabyte = 1024 * 1024;

FileRoute _by(MessagePath? path, {int? megabytes}) => FileRoute(
  path: path,
  maxBytes: megabytes == null ? null : BigInt.from(megabytes * _megabyte),
);

/// A picture in the photo library, so many megabytes large.
FakePicture _picture([int megabytes = 3]) =>
    FakePicture(demoPicture, bytes: megabytes * _megabyte);

const _unreadable = UsirError(
  kind: ErrorKind.invalidInput,
  code: 'USIR_CLIENT_INVALID_INPUT',
  message: 'not a picture (test)',
);

const _noFiles = UsirError(
  kind: ErrorKind.conflict,
  code: 'USIR_CHAT_FILE_TOO_LARGE',
  message: 'no way takes any (test)',
  params: ErrorParams(maxBytes: 0),
);

const _empty = UsirError(
  kind: ErrorKind.invalidInput,
  code: 'USIR_FILE_EMPTY',
  message: 'nothing in it (test)',
);

final _field = find.byType(TextField);
final _plus = key('input.attach');

Future<SendingConversation> _open(
  WidgetTester tester, {
  FileRoute route = const FileRoute(),
  Future<void> Function()? fetch,
  bool channel = false,
}) async {
  final conversation = SendingConversation(
    items: chatter(40),
    route: route,
    fetch: fetch,
  );
  await pumpPage(tester, conversationPage(conversation, channel: channel));
  return conversation;
}

/// Opens what can go besides text.
Future<void> _showSources(WidgetTester tester) => tapOn(tester, _plus);

/// Chooses [pictures] in the picker, which leads to the page that shows
/// them.
Future<void> _choose(WidgetTester tester, List<FakePicture> pictures) async {
  await _showSources(tester);
  systemOf(tester).pictures = pictures;
  await tapOn(tester, key('attach.pictures'));
}

/// Chooses the file [name] in the dialog of the phone.
Future<void> _chooseFile(WidgetTester tester, String name) async {
  await _showSources(tester);
  systemOf(tester).kept[name] = _anyFile;
  await tapOn(tester, key('attach.file'));
}

const _anyFile = MockBackup(userId: '@someone:usir.test', password: '');

/// The copies that are in the app's cache.
Iterable<String> _copies(WidgetTester tester) => systemOf(tester).written.keys;

/// Photos of all shapes, painted: high ones, wide ones and small ones.
Future<List<FakePicture>> _photos(WidgetTester tester, int count) async {
  const sky = [
    Color(0xff8fc7e8),
    Color(0xffe8b98f),
    Color(0xff39536e),
    Color(0xffc9d6a8),
  ];
  const shapes = [(480, 640), (640, 480), (900, 300), (400, 400), (300, 900)];
  final files = await tester.runAsync(
    () => Future.wait([
      for (var i = 0; i < count; i++)
        pictureFile(
          shapes[i % shapes.length].$1,
          shapes[i % shapes.length].$2,
          (canvas) => _paint(canvas, shapes[i % shapes.length], sky[i % 4]),
        ),
    ]),
  );
  return [
    for (final (index, file) in files!.indexed)
      FakePicture(file, bytes: (index + 2) * _megabyte),
  ];
}

void _paint(Canvas canvas, (int, int) shape, Color sky) {
  final size = Size(shape.$1.toDouble(), shape.$2.toDouble());
  final center = size.center(Offset.zero);
  canvas
    ..drawRect(Offset.zero & size, Paint()..color = sky)
    ..drawCircle(
      center.translate(60, -60),
      40,
      Paint()..color = const Color(0xfffff3c4),
    )
    ..drawPath(
      Path()
        ..moveTo(0, size.height)
        ..lineTo(center.dx, center.dy)
        ..lineTo(size.width, size.height)
        ..close(),
      Paint()..color = const Color(0xff3d7a4f),
    );
}

/// The page of a private chat whose files go through a relay.
Widget _chat() => conversationPage(
  SendingConversation(
    items: chatter(5),
    route: _by(MessagePath.relayed, megabytes: 100),
  ),
);

void main() {
  setUpGoldens();

  pageGolden('conversation_sources', page: _chat, act: _showSources);

  pageGolden(
    'send_pictures',
    page: _chat,
    act: (tester) async {
      await _choose(tester, await _photos(tester, 5));
      await loadImages(tester);
    },
  );

  pageGolden(
    'send_pictures_one',
    page: _chat,
    act: (tester) async {
      await _choose(tester, await _photos(tester, 1));
      await tapOn(tester, key('pictures.original'));
      await loadImages(tester);
    },
  );

  pageGolden(
    'send_pictures_problems',
    size: const Size(360, 1000),
    page: _chat,
    act: (tester) async {
      final photos = await _photos(tester, 5);
      await _choose(tester, [
        photos[0],
        FakePicture(photos[1].file, bytes: 140 * _megabyte),
        FakePicture(photos[2].file, readable: false),
        ...photos,
        ...photos.take(3),
      ]);
      await tapOn(tester, key('pictures.original'));
      await loadImages(tester);
    },
  );

  pageGolden(
    'send_file',
    page: _chat,
    act: (tester) => _chooseFile(tester, 'IMG_0141 五一假期爬山合影原片.heic'),
  );

  group('the plus sign', () {
    testWidgets('gives way to sending while there is a text', (tester) async {
      await _open(tester);
      expect(_plus, findsOneWidget);
      expect(key('input.send'), findsNothing);

      await typeInto(tester, _field, '我到了');
      expect(_plus, findsNothing);
      await tapOn(tester, key('input.send'));
      expect(_plus, findsOneWidget);
    });

    testWidgets('leads to the pictures and files, in place of the keyboard', (
      tester,
    ) async {
      await _open(tester);
      await tapOn(tester, _field);
      expect(tester.testTextInput.isVisible, isTrue);
      await _showSources(tester);
      expect(key('attach.pictures'), findsOneWidget);
      expect(key('attach.file'), findsOneWidget);
      expect(tester.testTextInput.isVisible, isFalse);

      // The emoji take their place, and the other way round.
      await tapOn(tester, key('input.emoji'));
      expect(key('attach.pictures'), findsNothing);
      expect(key('emoji.delete'), findsOneWidget);
      await _showSources(tester);
      expect(key('emoji.delete'), findsNothing);

      // The keyboard comes back with the same button.
      await _showSources(tester);
      expect(key('attach.pictures'), findsNothing);
      expect(tester.testTextInput.isVisible, isTrue);
    });

    testWidgets('closes with the back button, and when the user scrolls', (
      tester,
    ) async {
      await _open(tester);
      await _showSources(tester);
      await tester.binding.handlePopRoute();
      await settle(tester);
      expect(key('attach.pictures'), findsNothing);
      expect(_field, findsOneWidget);

      await _showSources(tester);
      await tester.drag(find.byType(AnchoredList), const Offset(0, 200));
      await settle(tester);
      expect(key('attach.pictures'), findsNothing);
      expect(tester.testTextInput.isVisible, isFalse);
    });

    for (final (route, channel, says) in [
      (_by(MessagePath.direct), false, '文件现在直接发到对方的手机，大小不限。'),
      (_by(MessagePath.relayed, megabytes: 100), false, '文件现在经中继发送，最大 100 MB。'),
      (_by(MessagePath.server, megabytes: 50), false, '文件经服务器发送，最大 50 MB。'),
      (_by(null), false, '现在连不上对方的手机，文件等连上以后再发。'),
      (_by(null, megabytes: 100), true, '文件经服务器发送，最大 100 MB。'),
      (_by(null), true, '文件经服务器发送。'),
    ]) {
      testWidgets('says which way a file goes: $says', (tester) async {
        await _open(tester, route: route, channel: channel);
        await _showSources(tester);
        expect(find.text(says), findsOneWidget);
      });
    }

    testWidgets('says nothing about the way while nobody knows', (
      tester,
    ) async {
      final answer = Completer<void>();
      await _open(
        tester,
        route: _by(MessagePath.relayed, megabytes: 100),
        fetch: () => answer.future,
      );
      await _showSources(tester);
      expect(key('attach.route'), findsNothing);

      answer.completeError(MockErrors.offline);
      await settle(tester);
      expect(key('attach.route'), findsNothing);
      expect(key('attach.pictures'), findsOneWidget);
    });
  });

  group('pictures', () {
    testWidgets('go one by one, as smaller versions, and show at the end', (
      tester,
    ) async {
      final conversation = await _open(tester);
      await _choose(tester, [_picture(), _picture(4)]);
      expect(find.text('发送图片'), findsOneWidget);
      expect(find.textContaining('原图一共 7 MB'), findsOneWidget);

      final copies = _copies(tester).toList();
      expect(copies, hasLength(2));
      expect(find.text('发送 2 张'), findsOneWidget);
      await tapOn(tester, key('pictures.send'));

      expect(find.byType(SendPicturesPage), findsNothing);
      expect(conversation.pictures, [(copies[0], false), (copies[1], false)]);
      // A name from the photo library would say when it was taken.
      expect((conversation.sent.first.content as NewContent_Image).name, null);
      // From now on they are the core library's.
      expect(_copies(tester), copies);
      final last = conversation.items.last as TimelineItem_Message;
      expect(bubble(last.message.messageId).hitTestable(), findsOneWidget);
      expect(tester.testTextInput.isVisible, isFalse);
    });

    testWidgets('go as the originals when the user wants that', (tester) async {
      final conversation = await _open(tester);
      await _choose(tester, [_picture()]);
      expect(find.text('发送'), findsOneWidget);
      expect(find.textContaining('拍摄的地点和相机的信息都会去掉'), findsOneWidget);
      await tapOn(tester, key('pictures.original'));
      await tapOn(tester, key('pictures.send'));

      expect(conversation.pictures.single.$2, isTrue);
    });

    testWidgets('answer the quoted message with the first one', (tester) async {
      final conversation = await _open(tester);
      await tester.longPress(bubble('40'));
      await settle(tester);
      await tapOn(tester, find.byIcon(Icons.format_quote));
      expect(key('input.cancelReply'), findsOneWidget);
      await _choose(tester, [_picture(), _picture()]);
      await tapOn(tester, key('pictures.send'));

      expect(
        [for (final message in conversation.sent) message.replyTo],
        ['40', null],
      );
      expect(key('input.cancelReply'), findsNothing);
    });

    testWidgets('can be left out', (tester) async {
      final conversation = await _open(tester);
      await _choose(tester, [_picture(1), _picture(2), _picture(4)]);
      final copies = _copies(tester).toList();
      await tapOn(tester, find.byTooltip('去掉第 2 张'));

      expect(_copies(tester), [copies[0], copies[2]]);
      expect(find.textContaining('原图一共 5 MB'), findsOneWidget);
      expect(find.text('发送 2 张'), findsOneWidget);

      // To leave out the only one the user goes back.
      await tapOn(tester, find.byTooltip('去掉第 1 张'));
      expect(find.byTooltip('去掉第 1 张'), findsNothing);
      await tapOn(tester, key('pictures.send'));
      expect(conversation.pictures, [(copies[2], false)]);
    });

    testWidgets('stay on the phone when the user goes back', (tester) async {
      final conversation = await _open(tester);
      await _choose(tester, [_picture(), _picture()]);
      expect(_copies(tester), hasLength(2));
      await goBack(tester);

      expect(conversation.sent, isEmpty);
      expect(_copies(tester), isEmpty);
      expect(tester.testTextInput.isVisible, isFalse);
    });

    testWidgets('are nothing when the user closes the picker', (tester) async {
      await _open(tester);
      await _choose(tester, const []);
      expect(find.byType(SendPicturesPage), findsNothing);
      expect(key('conversation.closeError'), findsNothing);
    });

    testWidgets('that did not go stay there, and say why', (tester) async {
      final conversation = await _open(tester);
      await _choose(tester, [_picture(), _picture(), _picture()]);
      final copies = _copies(tester).toList();
      conversation.refusal = MockErrors.storageFull;
      await tapOn(tester, key('pictures.send'));
      expect(find.textContaining('手机的存储空间不够了'), findsOneWidget);
      expect(find.text('发送 3 张'), findsOneWidget);
      expect(_copies(tester), copies);

      conversation.refusal = null;
      await tapOn(tester, key('pictures.send'));
      expect(conversation.pictures, [for (final copy in copies) (copy, false)]);
    });

    testWidgets('that cannot be read say which one it is', (tester) async {
      final conversation = await _open(tester);
      await _choose(tester, [_picture(), _picture()]);
      final copies = _copies(tester).toList();
      conversation.refusal = _unreadable;
      await tapOn(tester, key('pictures.send'));
      expect(find.textContaining('第 1 张图片读不出来'), findsOneWidget);

      await tapOn(tester, find.byTooltip('去掉第 1 张'));
      expect(find.textContaining('图片读不出来'), findsNothing);
      await tapOn(tester, key('pictures.send'));
      expect(find.textContaining('这张图片读不出来，发不了。'), findsOneWidget);

      conversation.refusal = null;
      await tapOn(tester, key('pictures.send'));
      expect(conversation.pictures, [(copies[1], false)]);
    });

    testWidgets('say the limit before an original goes that is too large', (
      tester,
    ) async {
      final conversation = await _open(
        tester,
        route: _by(MessagePath.relayed, megabytes: 100),
      );
      await _choose(tester, [_picture(3), _picture(140), _picture(101)]);
      // The smaller versions are small enough.
      expect(canTap(tester, key('pictures.send')), isTrue);
      expect(key('pictures.tooLarge'), findsNothing);

      await tapOn(tester, key('pictures.original'));
      expect(find.textContaining('有 2 张超过 100 MB，发不了原图'), findsOneWidget);
      expect(find.textContaining('文件现在经中继发送，最大 100 MB。'), findsOneWidget);
      expect(find.text('太大'), findsNWidgets(2));
      expect(canTap(tester, key('pictures.send')), isFalse);

      await tapOn(tester, find.byTooltip('去掉第 3 张'));
      await tapOn(tester, find.byTooltip('去掉第 2 张'));
      expect(key('pictures.tooLarge'), findsNothing);
      await tapOn(tester, key('pictures.send'));
      expect(conversation.pictures.single.$2, isTrue);
    });

    testWidgets('do not go where only messages do', (tester) async {
      final conversation = await _open(
        tester,
        route: _by(MessagePath.relayed, megabytes: 0),
      );
      await _choose(tester, [_picture()]);
      conversation.refusal = _noFiles;
      await tapOn(tester, key('pictures.send'));
      expect(find.textContaining('中继只转发消息，不转发文件'), findsOneWidget);

      // The original of that is not what is too much.
      await tapOn(tester, key('pictures.original'));
      expect(key('pictures.tooLarge'), findsNothing);
      await tapOn(tester, key('pictures.send'));
      expect(find.textContaining('中继只转发消息，不转发文件'), findsWidgets);
      expect(conversation.sent, isEmpty);
    });

    testWidgets('wait for the limit before an original goes', (tester) async {
      final answer = Completer<void>();
      final conversation = await _open(
        tester,
        route: _by(MessagePath.relayed, megabytes: 100),
        fetch: () => answer.future,
      );
      await _choose(tester, [_picture(140)]);
      await tapOn(tester, key('pictures.original'));
      await tapOn(tester, key('pictures.send'));
      expect(conversation.sent, isEmpty);
      expect(canTap(tester, key('pictures.send')), isFalse);

      answer.complete();
      await settle(tester);
      expect(conversation.sent, isEmpty);
      expect(find.textContaining('有 1 张超过 100 MB'), findsOneWidget);
      await tapOn(tester, key('pictures.original'));
      await tapOn(tester, key('pictures.send'));
      expect(conversation.pictures.single.$2, isFalse);
    });

    testWidgets('go as the originals when nobody knows the limit', (
      tester,
    ) async {
      final conversation = await _open(
        tester,
        fetch: () async => throw MockErrors.offline,
      );
      await _choose(tester, [_picture(140)]);
      await tapOn(tester, key('pictures.original'));
      await tapOn(tester, key('pictures.send'));
      expect(conversation.pictures.single.$2, isTrue);
    });

    testWidgets('say how many are missing, and why', (tester) async {
      final conversation = await _open(tester);
      await _choose(tester, [
        for (var i = 0; i < 12; i++)
          FakePicture(demoPicture, readable: i.isOdd),
      ]);
      expect(find.textContaining('有 5 张读不出来'), findsOneWidget);
      expect(find.textContaining('一次最多发 9 张，多选的 3 张没有放进来。'), findsOneWidget);
      await tapOn(tester, key('pictures.send'));
      expect(conversation.sent, hasLength(4));
    });

    testWidgets('say why there are none', (tester) async {
      await _open(tester);
      await _choose(tester, [FakePicture(demoPicture, readable: false)]);
      expect(find.byType(SendPicturesPage), findsNothing);
      expect(find.textContaining('读不了这个文件'), findsOneWidget);
      await tapOn(tester, key('conversation.closeError'));
      expect(find.textContaining('读不了这个文件'), findsNothing);

      systemOf(tester).fileError = MockErrors.storageFull;
      await tapOn(tester, key('attach.pictures'));
      expect(find.textContaining('手机的存储空间不够了'), findsOneWidget);
    });

    testWidgets('are deleted when the user has left meanwhile', (tester) async {
      await _open(tester);
      await _showSources(tester);
      final system = systemOf(tester)
        ..pictures = [_picture(), _picture()]
        ..picker = Completer();
      await tapOn(tester, key('attach.pictures'));
      expect(find.byType(CircularProgressIndicator), findsOneWidget);
      // One picker is open at a time.
      await tapOn(tester, key('attach.file'));
      expect(agree, findsNothing);

      await goBack(tester);
      await goBack(tester);
      expect(belowPage, findsOneWidget);
      system.picker!.complete();
      await settle(tester);
      expect(system.written, isEmpty);
      expect(find.byType(SendPicturesPage), findsNothing);
    });

    testWidgets('that have not gone stay when the user leaves', (tester) async {
      final conversation = await _open(tester);
      await _choose(tester, [_picture(), _picture(), _picture()]);
      final copies = _copies(tester).toList();
      conversation.taking = Completer();
      await tapOn(tester, key('pictures.send'));
      expect(key('pictures.leaveOut.1'), findsNothing);
      await goBack(tester);
      // The first one is under way.
      expect(_copies(tester), [copies[0]]);
      conversation.taking!.complete();
      await settle(tester);
      expect(conversation.pictures, [(copies[0], false)]);
      expect(_copies(tester), [copies[0]]);
    });

    testWidgets('that failed after the user left are deleted', (tester) async {
      final conversation = await _open(tester);
      await _choose(tester, [_picture()]);
      conversation
        ..taking = Completer()
        ..refusal = MockErrors.storageFull;
      await tapOn(tester, key('pictures.send'));
      await goBack(tester);
      expect(_copies(tester), hasLength(1));
      conversation.taking!.complete();
      await settle(tester);
      expect(conversation.sent, isEmpty);
      expect(_copies(tester), isEmpty);
    });

    testWidgets('wait on their page while the user may not write', (
      tester,
    ) async {
      final conversation = await _open(tester);
      await tester.longPress(bubble('40'));
      await settle(tester);
      await tapOn(tester, find.byIcon(Icons.format_quote));
      await _choose(tester, [_picture()]);
      conversation.current = closed(const NoSendReason.mutedAll());
      await tapOn(tester, key('pictures.send'));
      expect(find.byType(SendPicturesPage), findsOneWidget);
      expect(find.byType(NoticeCard), findsOneWidget);
      expect(conversation.sent, isEmpty);

      conversation.current = MockConversation.openState;
      await tapOn(tester, key('pictures.send'));
      expect(find.byType(SendPicturesPage), findsNothing);
      expect(conversation.sent.single.replyTo, '40');
      expect(key('input.cancelReply'), findsNothing);
    });
  });

  group('a file', () {
    testWidgets('goes after a question that says which way', (tester) async {
      final conversation = await _open(
        tester,
        route: _by(MessagePath.relayed, megabytes: 100),
      );
      await _chooseFile(tester, '装备清单.xlsx');
      expect(find.text('发送“装备清单.xlsx”？'), findsOneWidget);
      expect(find.text('文件现在经中继发送，最大 100 MB。'), findsOneWidget);
      await tapOn(tester, agree);

      expect(
        conversation.sent.single.content,
        isA<NewContent_File>().having((file) => file.name, 'name', '装备清单.xlsx'),
      );
      // The copy is the core library's.
      expect(systemOf(tester).files, hasLength(1));
      expect(tester.testTextInput.isVisible, isFalse);
    });

    testWidgets('stays on the phone when the user does not agree', (
      tester,
    ) async {
      final conversation = await _open(tester);
      await _chooseFile(tester, '装备清单.xlsx');
      await tapOn(tester, refuse);
      expect(conversation.sent, isEmpty);
      expect(systemOf(tester).files, isEmpty);
      expect(tester.testTextInput.isVisible, isFalse);
    });

    testWidgets('is nothing when the user closes the dialog', (tester) async {
      final conversation = await _open(tester);
      await _showSources(tester);
      await tapOn(tester, key('attach.file'));
      expect(agree, findsNothing);
      expect(conversation.sent, isEmpty);
      expect(systemOf(tester).files, isEmpty);
      // The user can try again.
      expect(key('attach.file'), findsOneWidget);
    });

    testWidgets('that is too large is told the limit before it goes', (
      tester,
    ) async {
      final conversation = await _open(
        tester,
        route: _by(MessagePath.relayed, megabytes: 100),
      );
      await _showSources(tester);
      systemOf(tester)
        ..kept['录像.zip'] = _anyFile
        ..sizes['录像.zip'] = 230 * _megabyte;
      await tapOn(tester, key('attach.file'));
      expect(find.text('文件太大了，最大只能 100 MB。'), findsOneWidget);
      expect(conversation.sent, isEmpty);
      expect(systemOf(tester).files, isEmpty);
    });

    testWidgets('does not go where only messages do', (tester) async {
      final conversation = await _open(
        tester,
        route: _by(MessagePath.relayed, megabytes: 0),
      );
      await _showSources(tester);
      expect(find.textContaining('中继只转发消息，不转发文件'), findsOneWidget);
      systemOf(tester)
        ..kept['装备清单.xlsx'] = _anyFile
        ..sizes['装备清单.xlsx'] = _megabyte;
      await tapOn(tester, key('attach.file'));
      expect(find.textContaining('中继只转发消息，不转发文件'), findsNWidgets(2));
      expect(conversation.sent, isEmpty);
    });

    testWidgets('can be as large as it likes straight to the other phone', (
      tester,
    ) async {
      final conversation = await _open(tester, route: _by(MessagePath.direct));
      await _showSources(tester);
      systemOf(tester)
        ..kept['录像.zip'] = _anyFile
        ..sizes['录像.zip'] = 2300 * _megabyte;
      await tapOn(tester, key('attach.file'));
      expect(find.text('文件现在直接发到对方的手机，大小不限。'), findsOneWidget);
      await tapOn(tester, agree);
      expect(conversation.sent, hasLength(1));
    });

    testWidgets('that is a picture goes without where it was taken', (
      tester,
    ) async {
      final conversation = await _open(tester);
      await _chooseFile(tester, '路线图.JPG');
      expect(find.textContaining('App 去不掉'), findsNothing);
      await tapOn(tester, agree);
      expect(
        conversation.sent.single.content,
        isA<NewContent_Image>()
            .having((image) => image.name, 'name', '路线图.JPG')
            .having((image) => image.original, 'original', isTrue),
      );
    });

    testWidgets('says when nobody can take out where it was taken', (
      tester,
    ) async {
      final conversation = await _open(tester);
      await _chooseFile(tester, 'IMG_0141.heic');
      expect(find.textContaining('App 去不掉，收到的人看得到。'), findsOneWidget);
      expect(find.text('原样发送'), findsOneWidget);
      await tapOn(tester, agree);
      expect(conversation.sent.single.content, isA<NewContent_File>());
    });

    testWidgets('that is no picture after all asks once more', (tester) async {
      final conversation = await _open(tester)
        ..refusal = _unreadable;
      await _chooseFile(tester, '路线图.jpg');
      await tapOn(tester, agree);
      expect(find.text('原样发送'), findsOneWidget);
      conversation.refusal = null;
      await tapOn(tester, agree);
      expect(conversation.sent.single.content, isA<NewContent_File>());
    });

    testWidgets('with nothing in it does not go, whatever its name', (
      tester,
    ) async {
      final conversation = await _open(tester)
        ..refusal = _empty;
      await _chooseFile(tester, '路线图.jpg');
      await tapOn(tester, agree);
      expect(find.text('这个文件是空的，没有内容可以发。'), findsOneWidget);
      expect(agree, findsNothing);
      expect(conversation.sent, isEmpty);
      expect(systemOf(tester).files, isEmpty);
    });

    testWidgets('that is large turns a wheel until it is taken in', (
      tester,
    ) async {
      final conversation = await _open(tester)
        ..taking = Completer();
      final wheel = find.descendant(
        of: _plus,
        matching: find.byType(CircularProgressIndicator),
      );
      await _chooseFile(tester, '全部照片.zip');
      expect(wheel, findsNothing);
      await tapOn(tester, agree);
      expect(wheel, findsOneWidget);
      expect(find.bySemanticsLabel('正在读取'), findsOneWidget);
      expect(tester.widget<IconButton>(_plus).onPressed, isNull);

      conversation.taking!.complete();
      await settle(tester);
      expect(wheel, findsNothing);
      expect(tester.widget<IconButton>(_plus).onPressed, isNotNull);
      expect(conversation.sent, hasLength(1));
    });

    testWidgets('that is taken in goes even when the user leaves', (
      tester,
    ) async {
      final conversation = await _open(tester)
        ..taking = Completer();
      await _chooseFile(tester, '全部照片.zip');
      await tapOn(tester, agree);
      await goBack(tester);
      expect(belowPage, findsOneWidget);
      conversation.taking!.complete();
      await settle(tester);
      expect(conversation.sent, hasLength(1));
    });

    testWidgets('that did not go says why', (tester) async {
      final conversation = await _open(tester)
        ..refusal = MockErrors.storageFull;
      for (final name in ['装备清单.xlsx', '路线图.jpg']) {
        await _chooseFile(tester, name);
        await tapOn(tester, agree);
        expect(find.textContaining('手机的存储空间不够了'), findsOneWidget);
        expect(agree, findsNothing);
        expect(systemOf(tester).files, isEmpty);
      }

      // The next one starts afresh.
      conversation.refusal = null;
      await _chooseFile(tester, '装备清单.xlsx');
      expect(find.textContaining('手机的存储空间不够了'), findsNothing);
      await tapOn(tester, agree);
      expect(conversation.sent, hasLength(1));
    });

    testWidgets('answers the quoted message', (tester) async {
      final conversation = await _open(tester);
      await tester.longPress(bubble('40'));
      await settle(tester);
      await tapOn(tester, find.byIcon(Icons.format_quote));
      await _chooseFile(tester, '装备清单.xlsx');
      await tapOn(tester, agree);
      expect(conversation.sent.single.replyTo, '40');
      expect(key('input.cancelReply'), findsNothing);
    });
  });
}
