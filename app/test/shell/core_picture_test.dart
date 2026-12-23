// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/shell/core_picture.dart';
import 'package:usir_app/shell/usir_shell.dart';

const _uri = 'mxc://usir.test/picture';

/// A core library that counts how often it is asked for a picture.
class _Core extends MockUsirApp {
  int asked = 0;
  int? size;

  @override
  Future<Uint8List> picture({required String uri, required int size}) {
    asked++;
    this.size = size;
    return super.picture(uri: uri, size: size);
  }
}

/// A picture file, [width] by [height] pixels in one colour.
Future<Uint8List> _file(int width, int height) async {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawPaint(Paint()..color = const Color(0xff00ff00));
  final picture = recorder.endRecording();
  final image = await picture.toImage(width, height);
  picture.dispose();
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  return bytes!.buffer.asUint8List();
}

/// Shows the picture of an account and waits until it is there or has
/// failed. Gives its pixels, wide and high, if there is one.
Future<(int, int)?> _show(WidgetTester tester, _Core core) async {
  await tester.pumpWidget(
    UsirShell(
      key: UniqueKey(),
      core: core,
      locale: const Locale('zh'),
      home: Builder(
        builder: (context) => Center(
          child: Avatar(
            id: 'x',
            name: 'Ada',
            image: CorePicture.maybe(context, _uri, width: 40),
            size: 40,
          ),
        ),
      ),
    ),
  );
  for (var i = 0; i < 5; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 20)),
    );
    await tester.pump();
  }
  final shown = find.byType(RawImage).evaluate();
  if (shown.isEmpty) return null;
  final image = (shown.single.widget as RawImage).image;
  return image == null ? null : (image.width, image.height);
}

void main() {
  setUpAll(installThrowingCore);
  tearDown(() => PaintingBinding.instance.imageCache.clear());

  testWidgets('fetches the picture once, no larger than it has to be', (
    tester,
  ) async {
    addTearDown(tester.view.reset);
    tester.view.devicePixelRatio = 2.5;
    final core = _Core();
    core.pictures[_uri] = (await tester.runAsync(() => _file(400, 300)))!;
    expect(await _show(tester, core), (133, 100));
    expect(core.size, 100);
    expect(find.text('A'), findsNothing);
    // From Flutter's image cache now.
    expect(await _show(tester, core), (133, 100));
    expect(core.asked, 1);
  });

  testWidgets('leaves a small picture as it is', (tester) async {
    addTearDown(tester.view.reset);
    tester.view.devicePixelRatio = 1;
    final core = _Core();
    core.pictures[_uri] = (await tester.runAsync(() => _file(30, 20)))!;
    expect(await _show(tester, core), (30, 20));
  });

  testWidgets('shows the letter without a picture, and asks again', (
    tester,
  ) async {
    final core = _Core();
    expect(await _show(tester, core), isNull);
    expect(find.text('A'), findsOneWidget);

    // Something that is no picture.
    core.pictures[_uri] = Uint8List.fromList([1, 2, 3]);
    expect(await _show(tester, core), isNull);
    expect(find.text('A'), findsOneWidget);

    core.pictures[_uri] = (await tester.runAsync(() => _file(30, 30)))!;
    expect(await _show(tester, core), (30, 30));
    expect(find.text('A'), findsNothing);
    expect(core.asked, 3);
  });

  testWidgets('there is nothing to fetch without an address', (tester) async {
    late CorePicture? found;
    await tester.pumpWidget(
      UsirShell(
        core: _Core(),
        locale: const Locale('zh'),
        home: Builder(
          builder: (context) {
            found = CorePicture.maybe(context, null, width: 40);
            return const SizedBox.shrink();
          },
        ),
      ),
    );
    expect(found, isNull);
  });
}
