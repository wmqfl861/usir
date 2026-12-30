// SPDX-License-Identifier: AGPL-3.0-only

// Draws the pages of the app that the home page of the website shows: those of
// the pictures for the stores, with the same made-up people. No test, and not
// named like one, so nothing runs it but web/site/tools/pictures.sh. That asks
// for one language at a time, as each has a font of its own.
//
//   PICTURES_LANGUAGE=zh PICTURES_DIRECTORY=/tmp/pictures \
//     flutter test test/stores/website.dart

import 'dart:io';
import 'dart:ui' as ui;

import 'package:clock/clock.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../integration_test/stores/content.dart';
import '../../integration_test/stores/pictures.dart';
import '../support/golden_fonts.dart';

/// The pages that the website shows.
const _pages = [
  StorePicture.channel,
  StorePicture.directory,
  StorePicture.chat,
  StorePicture.privacy,
];

/// The phone, in logical pixels, of which each is this many pixels wide: enough
/// for a picture of 260 pixels on a sharp screen. The clock would be at the top.
const _phone = Size(390, 810);
const _density = 4 / 3;
const _clock = FakeViewPadding(top: 24 * _density);

void main() {
  final language = _asked('PICTURES_LANGUAGE');
  final directory = Directory(_asked('PICTURES_DIRECTORY'));
  final content = StoreContent.all.singleWhere(
    (all) => all.language == language,
  );

  setUpAll(() async {
    installThrowingCore();
    WidgetsApp.debugAllowBannerOverride = false;
    // The quotation marks of the test font are as wide as Chinese characters.
    // Flutter comes with the font that Android has for English.
    final latin =
        '${_asked('FLUTTER_ROOT')}/bin/cache/artifacts/material_fonts';
    await switch (language) {
      'zh' => loadGoldenFonts(),
      _ => loadGoldenFonts([
        for (final weight in const ['Regular', 'Medium', 'Bold'])
          '$latin/Roboto-$weight.ttf',
      ]),
    };
  });
  tearDownAll(() => WidgetsApp.debugAllowBannerOverride = true);

  for (final page in _pages) {
    testWidgets('draws ${page.name} in $language', (tester) async {
      tester.view
        ..devicePixelRatio = _density
        ..physicalSize = _phone * _density
        ..padding = _clock
        ..viewPadding = _clock;
      addTearDown(tester.view.reset);
      await withClock(Clock.fixed(storeTime), () async {
        final app = await tester.runAsync(
          () => page.app(content, const NoSystemServices()),
        );
        await tester.pumpWidget(app!);
        await page.open(tester, content);
        await tester.runAsync(() async {
          for (final image in find.byType(Image).evaluate()) {
            await precacheImage((image.widget as Image).image, image);
          }
        });
        await tester.pumpAndSettle();
        await tester.runAsync(
          () => _write(tester, File('${directory.path}/${page.name}.png')),
        );
      });
    });
  }
}

String _asked(String name) =>
    Platform.environment[name] ?? (throw StateError('$name is not set'));

Future<void> _write(WidgetTester tester, File file) async {
  final layer = tester.binding.renderViews.single.debugLayer! as OffsetLayer;
  final screen = await layer.toImage(Offset.zero & tester.view.physicalSize);
  final png = await screen.toByteData(format: ui.ImageByteFormat.png);
  screen.dispose();
  file.parent.createSync(recursive: true);
  file.writeAsBytesSync(png!.buffer.asUint8List());
}
