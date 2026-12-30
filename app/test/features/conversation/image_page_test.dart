// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/conversation/image_page.dart';

import '../../support/pictures.dart' show plainPicture, seePicture;
import 'conversations.dart';

/// What a message says that has an image, which is as far as [state].
MessageContent _image(AttachmentState state) => MessageContent.image(
  file: AttachmentInfo(state: state),
  width: 480,
  height: 360,
);

/// A conversation with one image that is as far as [state]. The user sends
/// it when it has an own state, [sending].
MockConversation _conversation(AttachmentState state, {SendState? sending}) {
  final content = _image(state);
  return MockConversation(
      'images',
      items: [
        item(
          sending == null
              ? incoming('image', '', content: content)
              : outgoing('image', '', content: content, sending: sending),
        ),
      ],
    )
    ..thumbnailBytes['image'] = demoPicture
    ..mediaBytes['image'] = demoPicture;
}

/// Taps the image on the page of the conversation.
Future<void> _open(WidgetTester tester) async {
  await loadImages(tester);
  await tester.tap(key('message.image'));
  await settle(tester);
  await loadImages(tester);
}

final _whole = key('image.whole');

/// How large the image is, compared with the screen.
double _scale(WidgetTester tester) => tester
    .widget<InteractiveViewer>(find.byType(InteractiveViewer))
    .transformationController!
    .value
    .getMaxScaleOnAxis();

Future<void> _tapTwice(WidgetTester tester, Offset place) async {
  await tester.tapAt(place);
  await tester.pump(const Duration(milliseconds: 50));
  await tester.tapAt(place);
  await settle(tester);
}

void main() {
  setUpGoldens();

  late MockConversation failing;

  pageGolden(
    'image',
    page: () => conversationPage(_conversation(const AttachmentState.local())),
    act: _open,
  );

  pageGolden(
    'image_failed',
    core: appIn,
    page: () => conversationPage(
      failing = _conversation(const AttachmentState.remote()),
    ),
    act: (tester) async {
      await _open(tester);
      failing.finishTransfer('image', offline);
    },
  );

  testWidgets('shows an image that is here', (tester) async {
    final conversation = _conversation(const AttachmentState.local());
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    expect(find.byType(MessageImagePage), findsOneWidget);
    expect(_whole, findsOneWidget);
    expect(find.text('2026年7月1日'), findsOneWidget);
    expect(find.text('14:20'), findsOneWidget);

    await tester.tap(find.byTooltip('返回').last);
    await settle(tester);
    expect(find.byType(MessageImagePage), findsNothing);
  });

  testWidgets('fetches one that is not, and shows how far it is', (
    tester,
  ) async {
    final conversation = _conversation(const AttachmentState.remote());
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    expect(_whole, findsNothing);
    conversation.reportTransfer(
      'image',
      TaskProgress(
        done: BigInt.from(25),
        total: BigInt.from(100),
        stage: 'download',
      ),
    );
    await tester.pump();
    expect(
      tester
          .widget<CircularProgressIndicator>(
            find.byType(CircularProgressIndicator),
          )
          .value,
      0.25,
    );

    conversation.finishTransfer('image');
    await settle(tester);
    await loadImages(tester);
    expect(_whole, findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsNothing);
  });

  testWidgets('shows one that the user sends before it has left', (
    tester,
  ) async {
    for (final (state, sending) in [
      (const AttachmentState.transferring(), const SendState.sending()),
      (
        const AttachmentState.paused(),
        const SendState.waiting(reason: WaitReason.peerChoice),
      ),
      (
        const AttachmentState.failed(error: offline),
        const SendState.failed(error: offline),
      ),
    ]) {
      final conversation = _conversation(state, sending: sending);
      await pumpPage(tester, conversationPage(conversation));
      await _open(tester);
      expect(_whole, findsOneWidget);
      expect(find.byType(NoticeCard), findsNothing);
    }
  });

  testWidgets('one that did not come can be fetched again', (tester) async {
    final conversation = _conversation(const AttachmentState.remote());
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    conversation.finishTransfer('image', offline);
    await settle(tester);
    expect(find.text('连不上服务器。请检查网络，再试一次。'), findsOneWidget);

    await tester.tap(key('image.retry'));
    // The wheel does not stand still.
    await tester.pump();
    expect(find.text('连不上服务器。请检查网络，再试一次。'), findsNothing);
    conversation.finishTransfer('image');
    await settle(tester);
    await loadImages(tester);
    expect(_whole, findsOneWidget);
  });

  testWidgets('one that was gone comes when its message comes again', (
    tester,
  ) async {
    final conversation = _conversation(const AttachmentState.remote());
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    void becomes(AttachmentState state) => conversation.changeMessage(
      'image',
      (message) => message.copy(content: _image(state)),
    );
    for (var times = 0; times < 2; times++) {
      becomes(const AttachmentState.gone());
      await settle(tester);
      expect(find.text('图片已经不在了'), findsOneWidget);
      becomes(const AttachmentState.remote());
      await settle(tester);
      expect(find.text('图片已经不在了'), findsNothing);
      // It is on its way.
      final comes = _image(const AttachmentState.transferring());
      expect(conversation.message('image')!.content, comes);
    }

    conversation.finishTransfer('image');
    await settle(tester);
    await loadImages(tester);
    expect(_whole, findsOneWidget);
  });

  testWidgets('one that nobody vouched for goes with its message', (
    tester,
  ) async {
    const before = Color(0xffb71c1c);
    const after = Color(0xff1565c0);
    MessageView message(AttachmentState state, [UnprovenReason? unproven]) =>
        incoming('image', '', content: _image(state), unproven: unproven);
    final conversation = _conversation(const AttachmentState.local())
      ..changeMessage(
        'image',
        (_) => message(const AttachmentState.local(), UnprovenReason.oldBackup),
      )
      ..mediaBytes['image'] = await plainPicture(tester, before);
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    await seePicture(tester, on: _whole, color: before);

    // The other phone sends it once more, and it is not here yet.
    conversation
      ..mediaBytes['image'] = await plainPicture(tester, after)
      ..changeMessage('image', (_) => message(const AttachmentState.remote()));
    await settle(tester);
    expect(_whole, findsNothing);
    final comes = _image(const AttachmentState.transferring());
    expect(conversation.message('image')!.content, comes);
    conversation.finishTransfer('image');
    await settle(tester);
    await loadImages(tester);
    await seePicture(tester, on: _whole, color: after);
  });

  testWidgets('says why there is only the small version', (tester) async {
    const open = MockConversation.openState;
    final archive = closed(const NoSendReason.archive());
    final blocked = closed(const NoSendReason.peerBlocked());
    const here = SessionPhase.signedIn;
    const elsewhere = SessionPhase.readOnly;
    for (final (state, place, phase, text) in [
      (const AttachmentState.gone(), open, here, '图片已经不在了'),
      (const AttachmentState.gone(), open, elsewhere, '图片已经不在了'),
      (const AttachmentState.remote(), open, elsewhere, '这台手机上只有这张小图'),
      (const AttachmentState.gone(), archive, here, '备份文件里只有这张小图'),
      (const AttachmentState.paused(), open, here, '已暂停，对方打开 App 以后自动继续'),
      (const AttachmentState.paused(), blocked, here, '已暂停，取消拉黑以后自动继续'),
    ]) {
      final conversation = _conversation(state)..current = place;
      await pumpPage(
        tester,
        conversationPage(conversation),
        core: appIn(phase),
      );
      await _open(tester);
      expect(find.text(text), findsOneWidget);
      expect(_whole, findsNothing);
      // Nor is it asked for, or offered to be.
      expect(conversation.message('image')!.content, _image(state));
      expect(key('image.retry'), findsNothing);
    }
  });

  testWidgets('a file that is no image is said to be damaged', (tester) async {
    final conversation = _conversation(const AttachmentState.local())
      ..mediaBytes['image'] = Uint8List.fromList([1, 2, 3]);
    await pumpPage(tester, conversationPage(conversation));
    await loadImages(tester);
    await tester.tap(key('message.image'));
    await settle(tester);
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 50)),
    );
    await settle(tester);
    expect(find.text('这张图片打不开'), findsOneWidget);
  });

  testWidgets('one that the app must not show can still be saved', (
    tester,
  ) async {
    final conversation = _conversation(const AttachmentState.local())
      ..mediaError = MockErrors.invalidInput;
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    expect(find.text('这张图片打不开'), findsOneWidget);
    expect(_whole, findsNothing);
    // Trying again changes nothing.
    expect(find.byType(NoticeCard), findsNothing);
    expect(tester.widget<IconButton>(key('image.save')).onPressed, isNotNull);
  });

  testWidgets('another one than was sent is not kept', (tester) async {
    final conversation = _conversation(const AttachmentState.remote());
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    conversation.finishTransfer('image', notAsSent);
    await settle(tester);
    expect(find.text('服务器给的文件和发送者发的不一样，没有收下。可以请对方再发一次。'), findsOneWidget);
  });

  testWidgets('an error of reading it can be tried again', (tester) async {
    final conversation = _conversation(const AttachmentState.local());
    conversation.mediaBytes.remove('image');
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    expect(key('image.retry'), findsOneWidget);
    conversation.mediaBytes['image'] = demoPicture;
    await tester.tap(key('image.retry'));
    await settle(tester);
    await loadImages(tester);
    expect(key('image.retry'), findsNothing);
    expect(_whole, findsOneWidget);
  });

  testWidgets('an image that is taken back goes', (tester) async {
    final conversation = _conversation(const AttachmentState.local());
    await pumpPage(tester, conversationPage(conversation));
    await _open(tester);
    conversation.recallByOther('image');
    await settle(tester);
    expect(_whole, findsNothing);
    expect(find.text('图片已经不在了'), findsOneWidget);
  });

  testWidgets('two taps make it large where they are, and small again', (
    tester,
  ) async {
    await pumpPage(
      tester,
      conversationPage(_conversation(const AttachmentState.local())),
    );
    await _open(tester);
    expect(_scale(tester), 1);
    final area = tester.getRect(find.byType(InteractiveViewer));
    final corner = area.topLeft + const Offset(40, 30);
    await _tapTwice(tester, corner);
    expect(_scale(tester), 3);
    // What was under the finger is still there.
    final view = tester
        .widget<InteractiveViewer>(find.byType(InteractiveViewer))
        .transformationController!;
    expect(
      view.toScene(corner - area.topLeft),
      offsetMoreOrLessEquals(const Offset(40, 30)),
    );
    await _tapTwice(tester, area.center);
    expect(_scale(tester), 1);
  });
}
