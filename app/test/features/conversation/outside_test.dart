// SPDX-License-Identifier: AGPL-3.0-only

// What came with a message, on its way out of the app: opened in another
// one, kept elsewhere, or added to the photos.
@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/conversation/image_page.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart' show agree, refuse;
import 'conversations.dart';

/// A conversation whose files are really written, into the cache of [phone].
class _Files extends MockConversation {
  _Files(List<MessageView> messages)
    : super('chat', items: [for (final message in messages) item(message)]);

  FakeSystem? phone;

  /// How many files the app asked for.
  int exports = 0;

  /// What writing a file waits for, if anything.
  Completer<void>? writing;

  /// What writing one fails with, if anything.
  UsirError? error;

  /// The image has a small version and a large one.
  void withImage() {
    thumbnailBytes['image'] = demoPicture;
    mediaBytes['image'] = demoPicture;
  }

  @override
  Future<void> exportAttachment({
    required String messageId,
    required String path,
  }) async {
    exports++;
    await super.exportAttachment(messageId: messageId, path: path);
    await writing?.future;
    phone!.written[path] = demoPicture;
    if (error case final error?) throw error;
  }
}

MessageView _file(
  AttachmentState state, {
  String id = 'file',
  String? name = '装备清单.xlsx',
}) => incoming(
  id,
  '',
  content: MessageContent.file(
    file: AttachmentInfo(
      name: name,
      size: BigInt.from(2 * 1024 * 1024),
      state: state,
    ),
  ),
);

MessageView _image(AttachmentState state, {String? name}) => incoming(
  'image',
  '',
  at: DateTime(2026, 7, 1, 9, 5, 3),
  content: MessageContent.image(
    file: AttachmentInfo(name: name, state: state),
    width: 480,
    height: 360,
  ),
);

const _here = AttachmentState.local();

/// Shows the conversation with [messages].
Future<_Files> _open(WidgetTester tester, List<MessageView> messages) async {
  final conversation = _Files(messages)..withImage();
  await pumpPage(tester, conversationPage(conversation));
  await loadImages(tester);
  conversation.phone = systemOf(tester);
  return conversation;
}

/// Shows the image on a page of its own.
Future<void> _openImage(WidgetTester tester) async {
  await loadImages(tester);
  await tapOn(tester, key('message.image'));
  await loadImages(tester);
}

/// The file in the message [id].
Finder _row(String id) =>
    find.descendant(of: bubble(id), matching: key('message.file'));

/// What the menu of the message [id] offers.
Future<List<String>> _menuOf(WidgetTester tester, String id) async {
  await tester.longPress(bubble(id));
  await settle(tester);
  final entries = [
    for (final tile in tester.widgetList<ListTile>(find.byType(ListTile)))
      (tile.title! as Text).data!,
  ];
  await tester.tapAt(const Offset(10, 10));
  await settle(tester);
  return entries;
}

/// Chooses the entry [label] in the menu of the message [id].
Future<void> _choose(WidgetTester tester, String id, String label) async {
  await tester.longPress(bubble(id));
  await settle(tester);
  await tapOn(tester, find.text(label));
}

/// Whether the message [id] shows that its file is on its way.
bool _leaves(String id) => find
    .descendant(
      of: bubble(id),
      matching: find.byType(CircularProgressIndicator),
    )
    .evaluate()
    .isNotEmpty;

void main() {
  setUpGoldens();

  late _Files shown;

  pageGolden(
    'file_menu',
    page: () => conversationPage(_Files([_file(_here)])),
    act: (tester) => tester.longPress(bubble('file')),
  );

  pageGolden(
    'file_opens_nowhere',
    page: () =>
        conversationPage(shown = _Files([_file(_here, name: '路线.gpx')])),
    act: (tester) async {
      shown.phone = systemOf(tester)..opensFiles = false;
      await tapOn(tester, _row('file'));
    },
  );

  pageGolden(
    'file_leaves',
    page: () => conversationPage(
      shown = _Files([
        _file(_here),
        _file(_here, id: 'other', name: '集合地点.pdf'),
      ]),
    ),
    act: (tester) async {
      shown
        ..phone = systemOf(tester)
        ..writing = Completer();
      await tapOn(tester, _row('file'));
    },
  );

  pageGolden(
    'image_refused',
    page: () => conversationPage(shown = _Files([_image(_here)])..withImage()),
    act: (tester) async {
      shown.phone = systemOf(tester)..letsAddPictures = false;
      await _openImage(tester);
      await tapOn(tester, key('image.save'));
    },
  );

  group('a file', () {
    testWidgets('comes with a tap, and then opens with another', (
      tester,
    ) async {
      final conversation = await _open(tester, [
        _file(const AttachmentState.remote()),
      ]);
      final phone = systemOf(tester);
      await tapOn(tester, _row('file'));
      expect(key('message.cancelDownload'), findsOneWidget);
      // Nothing happens in between: there is a button to stop it.
      await tapOn(tester, _row('file'));
      expect(key('message.cancelDownload'), findsOneWidget);
      expect(phone.openedFiles, isEmpty);

      conversation.finishTransfer('file', offline);
      await settle(tester);
      expect(find.text('没有下载成功'), findsOneWidget);
      await tapOn(tester, _row('file'));
      conversation.finishTransfer('file');
      await settle(tester);
      await tapOn(tester, _row('file'));
      expect(phone.openedFiles, ['装备清单.xlsx']);
      expect(phone.written, isEmpty);
    });

    testWidgets('opens from the menu, which can keep a copy of it as well', (
      tester,
    ) async {
      await _open(tester, [_file(_here)]);
      final phone = systemOf(tester);
      expect(await _menuOf(tester, 'file'), [
        '用别的 App 打开',
        '另存到手机',
        '引用',
        '转发',
      ]);
      await _choose(tester, 'file', '用别的 App 打开');
      expect(phone.openedFiles, ['装备清单.xlsx']);

      await _choose(tester, 'file', '另存到手机');
      expect(phone.keptTexts, ['装备清单.xlsx']);
      expect(find.text('已经另存到手机'), findsOneWidget);
      expect(phone.written, isEmpty);
    });

    testWidgets('is not kept when the user closes the dialog', (tester) async {
      await _open(tester, [_file(_here)]);
      final phone = systemOf(tester)..closesDialog = true;
      await _choose(tester, 'file', '另存到手机');
      expect(phone.keptTexts, isEmpty);
      expect(find.text('已经另存到手机'), findsNothing);
      expect(phone.written, isEmpty);
    });

    testWidgets('that nothing opens can be kept instead', (tester) async {
      await _open(tester, [_file(_here)]);
      final phone = systemOf(tester)..opensFiles = false;
      await tapOn(tester, _row('file'));
      expect(find.text('没有能打开它的 App'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(phone.keptTexts, isEmpty);
      expect(phone.written, isEmpty);

      await tapOn(tester, _row('file'));
      await tapOn(tester, agree);
      expect(phone.keptTexts, ['装备清单.xlsx']);
      expect(find.text('已经另存到手机'), findsOneWidget);
      expect(phone.written, isEmpty);
    });

    testWidgets('that installs an app is only kept', (tester) async {
      await _open(tester, [
        _file(_here, name: 'U社 更新.APK'),
        _file(_here, id: 'none', name: null),
      ]);
      final phone = systemOf(tester);
      expect(await _menuOf(tester, 'file'), ['另存到手机', '引用', '转发']);
      await tapOn(tester, _row('file'));
      expect(phone.openedFiles, isEmpty);
      expect(phone.keptTexts, ['U社 更新.APK']);
      // One without a name can be anything, and the phone says what.
      await tapOn(tester, _row('none'));
      expect(phone.openedFiles, ['没有名字的文件']);
    });

    testWidgets('has none of that before it is here, or before it left', (
      tester,
    ) async {
      await _open(tester, [
        _file(const AttachmentState.remote(), id: 'remote'),
        _file(const AttachmentState.gone(), id: 'gone'),
        outgoing(
          'own',
          '',
          content: _file(const AttachmentState.transferring()).content,
          sending: const SendState.sending(),
        ),
      ]);
      expect(await _menuOf(tester, 'remote'), ['引用', '转发']);
      expect(await _menuOf(tester, 'gone'), isNot(contains('另存到手机')));
      expect(await _menuOf(tester, 'own'), isNot(contains('另存到手机')));
      final phone = systemOf(tester);
      for (final id in ['gone', 'own']) {
        await tapOn(tester, _row(id));
      }
      expect(phone.openedFiles, isEmpty);
      expect(phone.keptTexts, isEmpty);
    });

    testWidgets('takes its time, one after the other', (tester) async {
      final conversation = await _open(tester, [
        _file(_here),
        _file(_here, id: 'other', name: '集合地点.pdf'),
      ]);
      final phone = systemOf(tester);
      final writing = conversation.writing = Completer();
      await tapOn(tester, _row('file'));
      expect(_leaves('file'), isTrue);
      expect(_leaves('other'), isFalse);
      await tapOn(tester, _row('other'));
      expect(_leaves('file'), isTrue);
      expect(_leaves('other'), isFalse);

      writing.complete();
      await settle(tester);
      expect(_leaves('file'), isFalse);
      expect(phone.openedFiles, ['装备清单.xlsx']);
      await tapOn(tester, _row('other'));
      expect(phone.openedFiles, ['装备清单.xlsx', '集合地点.pdf']);
    });

    testWidgets('opens nothing once the user is elsewhere', (tester) async {
      final conversation = await _open(tester, [_file(_here)]);
      final phone = systemOf(tester);
      for (final label in ['用别的 App 打开', '另存到手机']) {
        final writing = conversation.writing = Completer();
        await _choose(tester, 'file', label);
        await goBack(tester);
        writing.complete();
        await settle(tester);
        expect(phone.openedFiles, isEmpty);
        expect(phone.keptTexts, isEmpty);
        expect(phone.written, isEmpty);
        await tapOn(tester, find.text('below'));
      }
    });

    testWidgets('says on the page why it did not leave', (tester) async {
      final conversation = await _open(tester, [_file(_here)])
        ..error = MockErrors.storageFull;
      final phone = systemOf(tester);
      await tapOn(tester, _row('file'));
      expect(find.textContaining('空间'), findsOneWidget);
      expect(phone.openedFiles, isEmpty);
      expect(phone.written, isEmpty);
      expect(_leaves('file'), isFalse);

      conversation.error = null;
      phone.fileError = const UsirError(
        kind: ErrorKind.internal,
        code: SystemErrorCodes.fileUnreadable,
        message: 'mock error for tests',
      );
      await tapOn(tester, _row('file'));
      expect(find.textContaining('空间'), findsNothing);
      expect(
        find.textContaining(SystemErrorCodes.fileUnreadable),
        findsOneWidget,
      );
      expect(phone.written, isEmpty);

      phone.fileError = null;
      await tapOn(tester, _row('file'));
      expect(find.byType(ErrorNotice), findsNothing);
      expect(phone.openedFiles, ['装备清单.xlsx']);
    });
  });

  group('an image', () {
    testWidgets('goes into the photos from the menu', (tester) async {
      await _open(tester, [_image(_here)]);
      final phone = systemOf(tester);
      expect(await _menuOf(tester, 'image'), ['存进相册', '引用', '转发']);
      await _choose(tester, 'image', '存进相册');
      // It came without a name, so it gets one from when it was sent.
      expect(phone.savedPictures, ['U社 2026-07-01 09.05.03']);
      expect(find.text('已经存进相册'), findsOneWidget);
      expect(phone.written, isEmpty);
    });

    testWidgets('goes there from its own page, under its own name', (
      tester,
    ) async {
      await _open(tester, [_image(_here, name: '山脊上的日落.jpg')]);
      final phone = systemOf(tester);
      await _openImage(tester);
      await tapOn(tester, key('image.save'));
      expect(phone.savedPictures, ['山脊上的日落.jpg']);
      expect(find.text('已经存进相册'), findsOneWidget);
      expect(find.byType(MessageImagePage), findsOneWidget);
      expect(phone.written, isEmpty);
    });

    testWidgets('goes nowhere before it is here', (tester) async {
      final conversation = await _open(tester, [
        _image(const AttachmentState.remote()),
      ]);
      expect(await _menuOf(tester, 'image'), ['引用', '转发']);
      await _openImage(tester);
      expect(key('image.save'), findsNothing);
      conversation.finishTransfer('image');
      await settle(tester);
      await loadImages(tester);
      expect(key('image.save'), findsOneWidget);
    });

    testWidgets('needs the permission of the user, who can give it later', (
      tester,
    ) async {
      await _open(tester, [_image(_here)]);
      final phone = systemOf(tester)..letsAddPictures = false;
      await _choose(tester, 'image', '存进相册');
      expect(find.text('没有存进相册'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(phone.appSettingsOpened, 0);

      await _choose(tester, 'image', '存进相册');
      await tapOn(tester, agree);
      expect(phone.appSettingsOpened, 1);
      expect(phone.written, isEmpty);

      phone.hasAppSettings = false;
      await _choose(tester, 'image', '存进相册');
      await tapOn(tester, agree);
      expect(find.textContaining('打不开'), findsOneWidget);

      phone.letsAddPictures = true;
      await _choose(tester, 'image', '存进相册');
      expect(phone.savedPictures, hasLength(1));
    });

    testWidgets('may be of a kind that the phone does not know', (
      tester,
    ) async {
      await _open(tester, [_image(_here)]);
      final phone = systemOf(tester)
        ..fileError = const UsirError(
          kind: ErrorKind.invalidInput,
          code: SystemErrorCodes.fileUnreadable,
          message: 'mock error for tests',
        );
      await _choose(tester, 'image', '存进相册');
      expect(find.text('手机认不出这张图片的格式。'), findsOneWidget);
      await tapOn(tester, key('dialog.ok'));
      expect(find.byType(ErrorNotice), findsNothing);
      expect(phone.written, isEmpty);
    });

    testWidgets('that was not saved can be saved with another tap', (
      tester,
    ) async {
      final conversation = await _open(tester, [_image(_here)])
        ..error = MockErrors.storageFull;
      final phone = systemOf(tester);
      await _openImage(tester);
      await tapOn(tester, key('image.save'));
      expect(find.textContaining('空间'), findsOneWidget);
      expect(key('image.whole'), findsOneWidget);

      conversation.error = null;
      await tapOn(tester, key('image.retry'));
      expect(find.byType(ErrorNotice), findsNothing);
      expect(phone.savedPictures, hasLength(1));
    });

    testWidgets('stays in the app when the user leaves its page', (
      tester,
    ) async {
      final conversation = await _open(tester, [_image(_here)]);
      final phone = systemOf(tester);
      final writing = conversation.writing = Completer();
      await _openImage(tester);
      await tapOn(tester, key('image.save'));
      // Not twice at the same time.
      await tapOn(tester, key('image.save'));
      expect(conversation.exports, 1);
      await goBack(tester);
      writing.complete();
      await settle(tester);
      expect(phone.savedPictures, isEmpty);
      expect(phone.written, isEmpty);
      expect(find.text('已经存进相册'), findsNothing);
    });
  });
}
