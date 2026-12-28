// SPDX-License-Identifier: AGPL-3.0-only

// The pages for the pictures in the stores open. tests/e2e/wp9/store_pictures.sh
// takes the pictures, on a phone and only before a version goes to the stores;
// here a change that moves one of the pages shows at once.

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/shell/system_services.dart';

import '../../integration_test/stores/content.dart';
import '../../integration_test/stores/pictures.dart';

void main() {
  test('Google Play and the App Store take that many', () {
    expect(StorePicture.values.length, inInclusiveRange(4, 8));
  });

  for (final content in StoreContent.all) {
    for (final picture in StorePicture.values) {
      testWidgets(picture.file(content), (tester) async {
        tester.view
          ..physicalSize = const Size(1080, 2400)
          ..devicePixelRatio = 2.625;
        addTearDown(tester.view.reset);
        await withClock(Clock.fixed(storeTime), () async {
          final app = await tester.runAsync(
            () => picture.app(content, const NoSystemServices()),
          );
          await tester.pumpWidget(app!);
          await picture.open(tester, content);
        });
      });
    }
  }
}
