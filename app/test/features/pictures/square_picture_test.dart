// SPDX-License-Identifier: AGPL-3.0-only

// Choosing a picture for an account or a community, and what of it shows.

@TestOn('linux')
library;

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/pictures/square_picture.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../support/fake_system.dart';
import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/pictures.dart';
import '../../support/taps.dart';

const _red = Color(0xffc62828);
const _green = Color(0xff2e7d32);
const _blue = Color(0xff1565c0);

void main() {
  setUpGoldens();

  late ui.Image landscape;
  setUpAll(() async => landscape = await drawLandscape());
  tearDownAll(() => landscape.dispose());

  Widget page(AvatarKind kind) => SquarePicturePage(
    picture: landscape.clone(),
    kind: kind,
    onUse: (_) async => throw MockErrors.offline,
  );

  pageGolden('square_picture_person', page: () => page(AvatarKind.person));

  pageGolden(
    'square_picture_community',
    page: () => page(AvatarKind.community),
    act: (tester) async {
      await tester.drag(key('picture.zoom'), const Offset(-60, 0));
      await tester.drag(key('picture.view'), const Offset(-80, 40));
      await tapOn(tester, key('picture.use'));
      await letPicturesLoad(
        tester,
        until: () => find.byType(ErrorNotice).evaluate().isNotEmpty,
      );
    },
  );

  /// The files that the user decided on.
  final used = <Uint8List>[];

  /// What keeps the app from using them, and until when it takes.
  UsirError? refusal;
  Completer<void>? answer;
  setUp(() {
    used.clear();
    refusal = null;
    answer = null;
  });

  /// Opens the picker, in which the user takes [file]. Goes on until
  /// [expected] is there.
  Future<void> open(
    WidgetTester tester,
    Uint8List? file, {
    UsirError? error,
    Type expected = SquarePicturePage,
  }) async {
    await pumpPage(tester, MockUsirApp(), const Text('the page below'));
    systemOf(tester)
      ..picture = file
      ..fileError = error;
    unawaited(
      chooseSquarePicture(
        tester.element(find.text('the page below')),
        kind: AvatarKind.person,
        onUse: (file) async {
          if (refusal case final refusal?) throw refusal;
          used.add(file);
          await answer?.future;
        },
        describe: (context, error) =>
            error.code == MockErrors.offline.code ? null : 'No room',
      ),
    );
    await letPicturesLoad(
      tester,
      until: () => find.byType(expected).evaluate().isNotEmpty,
    );
  }

  Future<PictureData> use(WidgetTester tester) async {
    await tester.tap(key('picture.use'));
    await letPicturesLoad(
      tester,
      until: () => find.byType(SquarePicturePage).evaluate().isEmpty,
    );
    return (await tester.runAsync(() => PictureData.of(used.single)))!;
  }

  /// Three stripes side by side, each [width] wide.
  Future<Uint8List> stripes(WidgetTester tester, {int width = 100}) async {
    void paint(Canvas canvas) {
      for (final (i, color) in [_red, _green, _blue].indexed) {
        canvas.drawRect(
          Offset(i * width.toDouble(), 0) & Size(width * 1.0, width * 2.0),
          Paint()..color = color,
        );
      }
    }

    final file = await tester.runAsync(
      () => pictureFile(width * 3, width * 2, paint),
    );
    return file!;
  }

  testWidgets('gives the middle, unless the user moves it', (tester) async {
    await open(tester, await stripes(tester));
    final cut = await use(tester);
    // As many pixels as the picture has there.
    expect(cut.size, const Size(200, 200));
    expect(cut.at(10, 100), _red);
    expect(cut.at(100, 100), _green);
    expect(cut.at(190, 100), _blue);
  });

  testWidgets('leaves what the user opens meanwhile alone', (tester) async {
    answer = Completer<void>();
    await open(tester, await stripes(tester));
    await tester.tap(key('picture.use'));
    await letPicturesLoad(tester, until: () => used.isNotEmpty);
    await goOnMeanwhile(tester, answer!);
    expect(find.byType(SquarePicturePage), findsNothing);
    expect(find.text('the page below'), findsOneWidget);
  });

  testWidgets('gives what shows after moving it', (tester) async {
    await open(tester, await stripes(tester));
    // Further than there is picture.
    await tester.drag(key('picture.view'), const Offset(300, 0));
    await settle(tester);
    final cut = await use(tester);
    expect(cut.at(10, 100), _red);
    expect(cut.at(90, 100), _red);
    expect(cut.at(110, 100), _green);
    expect(cut.at(190, 100), _green);
  });

  testWidgets('gives what shows after zooming in', (tester) async {
    await open(tester, await stripes(tester));
    final slider = tester.widget<Slider>(key('picture.zoom'));
    expect(slider.value, 1);
    slider.onChanged!(2);
    await tester.pump();
    expect(tester.widget<Slider>(key('picture.zoom')).value, 2);
    expect(
      tester.getSemantics(key('picture.zoom')),
      isSemantics(label: '放大', value: '200%', isSlider: true),
    );
    final cut = await use(tester);
    // Half as wide around the same middle, which is all in one stripe.
    expect(cut.size, const Size(100, 100));
    for (final x in [2, 50, 97]) {
      expect(cut.at(x, 50), _green);
    }
  });

  testWidgets('makes a large picture smaller', (tester) async {
    await open(tester, await stripes(tester, width: 1000));
    final cut = await use(tester);
    expect(cut.size, Size.square(SquarePicturePage.maxSide.toDouble()));
    expect(cut.at(256, 256), _green);
  });

  testWidgets('keeps only the picture of a photo, the right way up', (
    tester,
  ) async {
    // 60 by 40 pixels, the left half red and the right half blue. It says that
    // the phone was held upright, which makes left the top, and "taken at
    // home".
    final photo = File('test/features/pictures/photo.jpg').readAsBytesSync();
    expect(String.fromCharCodes(photo), contains('taken at home'));
    await open(tester, photo);
    final cut = await use(tester);
    expect(cut.size, const Size(40, 40));
    // The colours of a JPEG file are not exact.
    for (final x in [2, 37]) {
      expect(cut.at(x, 5).r, greaterThan(0.7));
      expect(cut.at(x, 35).b, greaterThan(0.7));
    }
    expect(String.fromCharCodes(used.single), isNot(contains('taken')));
  });

  testWidgets('takes a very long picture', (tester) async {
    // Longer than phones can draw.
    final file = await tester.runAsync(
      () => pictureFile(20, 9000, (canvas) {
        canvas
          ..drawColor(_red, BlendMode.src)
          ..drawRect(
            const Rect.fromLTWH(0, 4400, 20, 200),
            Paint()..color = _green,
          );
      }),
    );
    await open(tester, file);
    final cut = await use(tester);
    expect(cut.size, const Size(9, 9));
    expect(cut.at(4, 4), _green);
  });

  testWidgets('puts white behind what is see-through', (tester) async {
    final file = await tester.runAsync(() => pictureFile(40, 40, (_) {}));
    await open(tester, file);
    expect((await use(tester)).at(20, 20), const Color(0xffffffff));
  });

  testWidgets('stays open until the picture is used', (tester) async {
    await open(tester, await stripes(tester));
    for (final (error, text) in [
      (MockErrors.offline, '连不上服务器'),
      (MockErrors.storageFull, 'No room'),
    ]) {
      refusal = error;
      await tester.tap(key('picture.use'));
      await letPicturesLoad(
        tester,
        until: () => find.textContaining(text).evaluate().isNotEmpty,
      );
    }
    refusal = null;
    await use(tester);
  });

  testWidgets('can be closed without using it', (tester) async {
    await open(tester, await stripes(tester));
    await tapOn(tester, find.byType(CloseButton));
    expect(find.byType(SquarePicturePage), findsNothing);
    expect(used, isEmpty);
  });

  testWidgets('opens nothing when the user takes no picture', (tester) async {
    await open(tester, null, expected: Text);
    expect(find.byType(SquarePicturePage), findsNothing);
    expect(find.byType(AlertDialog), findsNothing);
  });

  testWidgets('says what is wrong with a file', (tester) async {
    for (final (file, error, title) in [
      (Uint8List.fromList('no picture'.codeUnits), null, '这张图片打不开'),
      (Uint8List(64 * 1024 * 1024 + 1), null, '这张图片太大了'),
      (
        null,
        const UsirError(
          kind: ErrorKind.unavailable,
          code: SystemErrorCodes.fileUnreadable,
          message: 'it is in the cloud',
        ),
        '这张图片打不开',
      ),
      (null, MockErrors.storageFull, '存储空间'),
    ]) {
      await open(tester, file, error: error, expected: AlertDialog);
      expect(find.textContaining(title), findsOneWidget);
      expect(find.byType(SquarePicturePage), findsNothing);
      await tapOn(tester, key('dialog.ok'));
    }
  });
}
