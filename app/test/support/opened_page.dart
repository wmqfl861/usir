// SPDX-License-Identifier: AGPL-3.0-only

// Opens a page as the app does, for the tests that use it.

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/navigation.dart';
import 'package:usir_app/shell/usir_shell.dart';

import 'fake_system.dart';
import 'page_goldens.dart';
import 'taps.dart';

/// Shows [page] on [core], in Chinese, opened from another page, so that it
/// can close. The time stands still at [pictureTime] while it opens. The page
/// runs on a [FakeSystem], which the test gets with [systemOf].
Future<void> pumpPage(WidgetTester tester, UsirApp core, Widget page) =>
    withClock(Clock.fixed(pictureTime), () async {
      await tester.pumpWidget(
        UsirShell(
          // A new state every time.
          key: UniqueKey(),
          core: core,
          system: FakeSystem(core is MockUsirApp ? core : null),
          locale: const Locale('zh'),
          home: Scaffold(
            body: Builder(
              builder: (context) => Center(
                child: TextButton(
                  onPressed: () => openPage<void>(context, page),
                  child: const Text('below'),
                ),
              ),
            ),
          ),
        ),
      );
      // The app shows its pages once it knows that it is not locked.
      await tester.pump();
      await tester.tap(find.text('below'));
      await settle(tester);
    });

/// The page below the one that [pumpPage] shows: it is there once that one
/// is closed.
final belowPage = find.text('below');

/// Has [answer] come only after the user has opened something else on top of
/// the page that waits for it, by a notification or a link in another app.
/// That is there until they go back; before that they have done [act], where
/// the page says something in a dialog.
Future<void> goOnMeanwhile(
  WidgetTester tester,
  Completer<void> answer, {
  Future<void> Function()? act,
}) async {
  final another = find.text('another');
  openPage<void>(
    tester.element(find.byType(Navigator)),
    const Scaffold(body: Text('another')),
  ).ignore();
  await settle(tester);
  expect(another, findsOneWidget);
  answer.complete();
  await settle(tester);
  await act?.call();
  expect(another, findsOneWidget);
  await tester.binding.handlePopRoute();
  await settle(tester);
  expect(another, findsNothing);
}

/// Finds widgets by how the text of their key starts, where the mock core
/// numbers the rest as it likes.
Finder keyStarting(String start) => find.byWidgetPredicate(
  (widget) => switch (widget.key) {
    ValueKey<String>(:final value) => value.startsWith(start),
    _ => false,
  },
);

/// Whether [text] shows to its end.
bool showsWhole(WidgetTester tester, String text) => !tester
    .renderObject<RenderParagraph>(
      find.descendant(of: find.text(text), matching: find.byType(RichText)),
    )
    .didExceedMaxLines;

/// The button of a question that agrees, and the one that does not.
final agree = key('dialog.confirm');
final refuse = find.text('取消');
