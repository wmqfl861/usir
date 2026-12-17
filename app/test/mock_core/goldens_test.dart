// SPDX-License-Identifier: AGPL-3.0-only

// Screenshots of the shell on the mock core, compared with the pictures in
// goldens/. Text is drawn with the test font (test/support/golden_fonts.dart),
// so the pictures are the same on every Linux machine; other systems draw a
// little differently, so these tests run on Linux only, as on CI.
//
// After a change of the layout, draw the pictures again on Linux and look at
// every one of them before committing:
//   flutter test --update-goldens test/mock_core/goldens_test.dart
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/core_harness.dart';
import '../support/golden_fonts.dart';

/// A phone of 360 × 780 logical pixels, drawn at twice the size.
const _screen = Size(720, 1560);

/// What each tab shows on a fresh mock core, by language.
const _shown = {
  'messages': {'zh': '还没有私聊', 'en': 'No private chats yet'},
  'communities': {'zh': '还没有加入社群', 'en': 'You have not joined a community yet'},
  'me': {'zh': '未登录', 'en': 'Not signed in'},
};

void main() {
  setUpAll(() async {
    installThrowingCore();
    await loadGoldenFonts();
    // As in screenshots that `flutter run` takes: without the debug banner.
    WidgetsApp.debugAllowBannerOverride = false;
  });
  tearDownAll(() => WidgetsApp.debugAllowBannerOverride = true);

  for (final locale in supportedLocales) {
    final language = locale.languageCode;
    for (final MapEntry(key: tab, value: texts) in _shown.entries) {
      testWidgets('the $tab tab in $language', (tester) async {
        tester.view.physicalSize = _screen;
        tester.view.devicePixelRatio = 2;
        addTearDown(tester.view.reset);

        await tester.pumpWidget(UsirShell(core: MockUsirApp(), locale: locale));
        await tester.tap(find.byKey(Key('tab.$tab')));
        await pumpUntilFound(tester, find.text(texts[language]!));
        await tester.pumpAndSettle();

        await expectLater(
          find.byType(UsirShell),
          matchesGoldenFile('goldens/${tab}_$language.png'),
        );
      });
    }
  }
}
