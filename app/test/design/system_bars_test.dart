// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/shell/usir_shell.dart';

/// Shows [page] as the app's first page, in light or dark.
Future<void> _show(WidgetTester tester, Widget page, ThemeMode mode) =>
    tester.pumpWidget(UsirFrame(key: UniqueKey(), themeMode: mode, home: page));

/// The colours of the clock and of the buttons at the bottom.
(Brightness?, Brightness?) get _icons {
  final style = SystemChrome.latestStyle!;
  return (
    style.statusBarIconBrightness,
    style.systemNavigationBarIconBrightness,
  );
}

const _dark = (Brightness.dark, Brightness.dark);
const _white = (Brightness.light, Brightness.light);

/// A page that is dark in both themes.
final _darkPage = Theme(
  data: usirTheme(Brightness.dark),
  child: const UsirPage.custom(title: '图片', body: SizedBox.expand()),
);

/// The page goes on behind the buttons, as from Android 10 on.
void _putBehindButtons(WidgetTester tester) {
  addTearDown(tester.view.reset);
  const buttons = FakeViewPadding(bottom: 48);
  tester.view
    ..padding = buttons
    ..viewPadding = buttons;
}

void main() {
  for (final (mode, icons) in [
    (ThemeMode.light, _dark),
    (ThemeMode.dark, _white),
  ]) {
    testWidgets('the clock and the buttons can be seen, ${mode.name}', (
      tester,
    ) async {
      _putBehindButtons(tester);
      // Without a bar of its own, as the very first page.
      await _show(tester, const Scaffold(), mode);
      expect(_icons, icons);

      await _show(tester, const UsirPage(title: '我的', children: []), mode);
      expect(_icons, icons);
      final style = SystemChrome.latestStyle!;
      expect(style.statusBarColor, Colors.transparent);
      expect(style.systemNavigationBarColor, Colors.transparent);
    });
  }

  testWidgets('they are white on a page that is dark in both themes', (
    tester,
  ) async {
    _putBehindButtons(tester);
    await _show(tester, _darkPage, ThemeMode.light);
    expect(_icons, _white);
    final style = SystemChrome.latestStyle!;
    expect(style.systemNavigationBarColor, Colors.transparent);
  });

  testWidgets('where the page ends above the buttons, their strip has its '
      'colour', (tester) async {
    for (final (page, brightness, icons) in [
      (const UsirPage(title: '我的', children: []), Brightness.light, _dark),
      (_darkPage, Brightness.dark, _white),
    ]) {
      await _show(tester, page, ThemeMode.light);
      expect(_icons, icons);
      expect(
        SystemChrome.latestStyle!.systemNavigationBarColor,
        usirTheme(brightness).scaffoldBackgroundColor,
      );
    }
  });

  testWidgets('iPhones get the brightness of the page', (tester) async {
    for (final (mode, page) in [
      (ThemeMode.light, Brightness.light),
      (ThemeMode.dark, Brightness.dark),
    ]) {
      await _show(tester, const Scaffold(), mode);
      expect(SystemChrome.latestStyle!.statusBarBrightness, page);
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('only Android has to be asked for the whole screen', (
    tester,
  ) async {
    final modes = <Object?>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'SystemChrome.setEnabledSystemUIMode') {
          modes.add(call.arguments);
        }
        return null;
      },
    );
    useWholeScreen();
    await tester.pump();
    expect(modes, switch (debugDefaultTargetPlatformOverride) {
      TargetPlatform.android => ['SystemUiMode.edgeToEdge'],
      _ => isEmpty,
    });
  }, variant: TargetPlatformVariant.mobile());
}
