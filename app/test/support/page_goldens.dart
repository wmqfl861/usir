// SPDX-License-Identifier: AGPL-3.0-only

// Pictures of pages, compared with the ones next to the test. See "App 的
// 界面测试" in CONTRIBUTING.md.

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:clock/clock.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/platform/push.dart';
import 'package:usir_app/platform/updates.dart';
import 'package:usir_app/shell/languages.dart';
import 'package:usir_app/shell/usir_shell.dart';

import 'fake_system.dart';
import 'golden_fonts.dart';
import 'read_aloud.dart';
import 'readable_text.dart';

/// The phone in the pictures, in logical pixels.
const phone = Size(360, 780);

/// The smallest phone the app has to work on, with the largest text that a
/// phone can ask for: that of an iPhone with "larger accessibility sizes".
const smallPhone = Size(320, 568);
const largeText = 53 / 17;

/// What a phone puts over the page: the clock at the top, and at the bottom
/// the three buttons of Android, which are higher than anything else there.
const _bars = FakeViewPadding(top: 24, bottom: 48);

/// The pictures without the name of a page: it is still being loaded, or they
/// show what several pages have in them, one below the other.
const _nameless = {
  'chat_loading',
  'community_outside',
  'contact_others',
  'scroll_test_failed',
  'scroll_test_passed',
};

/// The pictures of a tab. The bar with the tabs, which is not there, is what
/// keeps clear of the phone's buttons.
const _tabs = {
  'communities',
  'communities_past',
  'communities_read_only',
  'messages',
};

/// What time it is in the pictures: a Wednesday afternoon, wherever the
/// machine is.
final pictureTime = DateTime(2026, 7, 1, 14, 30);

/// When all that the pages tell of is long ago. Dates then have the year: no
/// time in a list is wider.
final _longAfter = pictureTime.copyWith(year: pictureTime.year + 1);

/// The space between the phones in a picture, which has one pixel per
/// logical pixel: enough to see everything, and small enough to keep a
/// picture of every page in the repository.
const _gap = 12;

/// Prepares a test file for [pageGolden]; call it at the start of `main`.
void setUpGoldens() {
  setUpAll(() async {
    installThrowingCore();
    await loadGoldenFonts();
    // As in screenshots that `flutter run` takes: without the debug banner.
    WidgetsApp.debugAllowBannerOverride = false;
  });
  tearDownAll(() => WidgetsApp.debugAllowBannerOverride = true);
}

/// Defines a test that compares [page] with the picture
/// `goldens/<name>.png` next to the test file. The picture shows the page
/// four times: in Chinese and in English, light and dark.
///
/// [core] makes the core library that the page runs on, a new one each
/// time; an empty mock core by default. [act] brings the page into the state
/// to show, such as by a tap; it runs in every language, so it finds things
/// by their keys and not by their texts. [opened] says that the page was
/// opened from another one and has an arrow that leads back. The time stands
/// still at [pictureTime].
///
/// The page runs on a [FakeSystem], which [act] gets with [systemOf]. [push]
/// makes what the phone does about notices of new messages, and [updates]
/// those of the app from the website, for the pages that speak of them; without
/// it they do not.
///
/// The test also checks what holds for every page:
///
/// - what can be tapped is at least 48 pixels wide and high and has a name
///   for screen readers, and the text stands out from its background;
/// - screen readers say the name of the page when it opens;
/// - on a small phone with the largest text, in both languages, nothing
///   overflows, from the top of the page to its end, and nothing of it stays
///   behind the clock or the phone's buttons, also a year later, when the
///   dates have the year; not then if the page [ends], such as one about
///   somebody who is muted for a day.
void pageGolden(
  String name, {
  required Widget Function() page,
  UsirApp Function()? core,
  PhonePush Function()? push,
  AppUpdates Function()? updates,
  Future<void> Function(WidgetTester tester)? act,
  bool opened = true,
  bool ends = false,
  Size size = phone,
}) {
  Future<void> show(
    WidgetTester tester,
    Locale locale,
    ThemeMode mode, {
    DateTime? now,
  }) => withClock(Clock.fixed(now ?? pictureTime), () async {
    // The app has started long ago, so the phone also shows a page that is
    // still loading.
    await tester.pumpWidget(const SizedBox.shrink());
    final app = withClock(
      Clock.fixed(pictureTime),
      () => core?.call() ?? MockUsirApp(),
    );
    await tester.pumpWidget(
      UsirShell(
        // A new state every time.
        key: UniqueKey(),
        core: app,
        system: FakeSystem(app is MockUsirApp ? app : null),
        push: push?.call(),
        updates: updates?.call(),
        locale: locale,
        themeMode: mode,
        home: opened ? const SizedBox.shrink() : page(),
      ),
    );
    if (opened) {
      // Out of sight until the app knows that it is not locked.
      final navigator = find.byType(Navigator, skipOffstage: false).first;
      tester
          .state<NavigatorState>(navigator)
          .push(MaterialPageRoute<void>(builder: (context) => page()));
    }
    await settle(tester);
    if (act != null) {
      await act(tester);
      await settle(tester);
    }
  });

  testWidgets('picture of $name', (tester) async {
    addTearDown(tester.view.reset);
    final semantics = tester.ensureSemantics();
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;

    final phones = <ui.Image>[];
    for (final locale in supportedLocales) {
      for (final mode in [ThemeMode.light, ThemeMode.dark]) {
        await show(tester, locale, mode);
        final reason = '$name in ${locale.languageCode}, ${mode.name}';
        for (final guideline in [
          androidTapTargetGuideline,
          labeledTapTargetGuideline,
        ]) {
          await expectLater(tester, meetsGuideline(guideline), reason: reason);
        }
        expect(
          namesOfPage(tester),
          _nameless.contains(name) ? isEmpty : isNotEmpty,
          reason: reason,
        );
        final screen = (await tester.runAsync(() => _capture(tester)))!;
        phones.add(screen);
        expect(
          await tester.runAsync(() => textsThatFade(tester, screen)),
          isEmpty,
          reason: reason,
        );
      }
    }
    final picture = (await tester.runAsync(() => _sideBySide(phones)))!;
    await expectLater(picture, matchesGoldenFile('goldens/$name.png'));
    for (final image in [...phones, picture]) {
      image.dispose();
    }
    semantics.dispose();
  });

  testWidgets('$name on a small phone with large text', (tester) async {
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    tester.view.devicePixelRatio = 1;
    tester.view
      ..physicalSize = smallPhone + Offset(0, _bars.top + _bars.bottom)
      ..padding = _bars
      ..viewPadding = _bars;
    tester.platformDispatcher.textScaleFactorTestValue = largeText;
    for (final now in [pictureTime, if (!ends) _longAfter]) {
      // What comes onto the screen while it scrolls asks for the time too.
      await withClock(Clock.fixed(now), () async {
        for (final locale in supportedLocales) {
          // Whatever overflows reports an error, which fails the test, but
          // only once it is on the screen.
          await show(tester, locale, ThemeMode.light, now: now);
          final reason = '$name in ${locale.languageCode}, ${now.year}';
          expect(
            textsBehindBars(tester, top: _bars.top),
            isEmpty,
            reason: reason,
          );
          if (await _readToTheEnd(tester) && !_tabs.contains(name)) {
            expect(
              textsBehindBars(tester, bottom: _bars.bottom),
              isEmpty,
              reason: reason,
            );
          }
        }
      });
    }
  });
}

/// Everything on the screen that scrolls up and down, except for the text
/// in a field.
List<ScrollableState> listsOnScreen(WidgetTester tester) {
  final lists = find.byWidgetPredicate(
    (widget) =>
        widget is Scrollable &&
        axisDirectionToAxis(widget.axisDirection) == Axis.vertical,
  );
  final texts = find
      .descendant(of: find.byType(EditableText), matching: lists)
      .evaluate()
      .toSet();
  return [
    for (final element in lists.evaluate())
      if (!texts.contains(element))
        (element as StatefulElement).state as ScrollableState,
  ];
}

/// Moves everything on the screen that scrolls up and down to its end, a
/// piece at a time. Says whether it got there.
Future<bool> _readToTheEnd(WidgetTester tester) async {
  for (final list in listsOnScreen(tester)) {
    // A list only guesses how long it is, and some get longer as they are
    // read.
    for (var i = 0; list.mounted; i++) {
      final position = list.position;
      if (position.pixels >= position.maxScrollExtent) {
        await settle(tester);
        if (!list.mounted || position.pixels >= position.maxScrollExtent) {
          break;
        }
      }
      if (i == _mostScreens) return false;
      position.jumpTo(
        math.min(
          position.pixels + position.viewportDimension * 0.8,
          position.maxScrollExtent,
        ),
      );
      await tester.pump();
    }
  }
  return true;
}

/// How far [_readToTheEnd] reads at most.
const _mostScreens = 40;

/// Lets a page finish what it is doing: its opening, and answers of the mock
/// core. Unlike `pumpAndSettle` it also ends while a wheel turns, always at
/// the same moment, so that the pictures stay the same.
Future<void> settle(WidgetTester tester) async {
  final binding = tester.binding;
  for (var i = 0; i < 4; i++) {
    final waits = !binding.sendFramesToEngine;
    await tester.pump(const Duration(milliseconds: 250));
    // A phone draws the page that comes after its start screen by itself, see
    // [KeepStartScreen]; in a test nothing does.
    if (waits && binding.sendFramesToEngine) {
      binding.scheduleFrame();
      await tester.pump();
    }
  }
}

/// The whole screen, dialogs included.
Future<ui.Image> _capture(WidgetTester tester) {
  final view = tester.binding.renderViews.single;
  return (view.debugLayer! as OffsetLayer).toImage(view.paintBounds);
}

/// One picture of all [phones] in a row.
Future<ui.Image> _sideBySide(List<ui.Image> phones) {
  final step = phones.first.width + _gap;
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder)
    ..drawColor(const Color(0xff9aa0a8), BlendMode.src);
  for (final (index, image) in phones.indexed) {
    canvas.drawImage(
      image,
      Offset((_gap + step * index).toDouble(), _gap.toDouble()),
      Paint(),
    );
  }
  final picture = recorder.endRecording();
  return picture
      .toImage(_gap + step * phones.length, phones.first.height + 2 * _gap)
      .whenComplete(picture.dispose);
}
