// SPDX-License-Identifier: AGPL-3.0-only

// What a page closes with, and what stays when it goes on after waiting.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/shell/navigation.dart';

void main() {
  /// A page that is through with what it was opened for once [isDone].
  Widget page({required bool isDone}) {
    final page = Scaffold(appBar: AppBar(), body: const Text('page'));
    return isDone ? PageResult(result: true, child: page) : page;
  }

  /// Opens [page] above another one, and gives what it closes with once the
  /// user has done [leave].
  Future<bool?> closedWith(
    WidgetTester tester,
    Widget page,
    Future<void> Function() leave,
  ) async {
    await tester.pumpWidget(
      MaterialApp(key: UniqueKey(), home: const Scaffold()),
    );
    final result = openPage<bool>(tester.element(find.byType(Scaffold)), page);
    await tester.pumpAndSettle();
    await leave();
    await tester.pumpAndSettle();
    expect(find.text('page'), findsNothing);
    return result;
  }

  testWidgets('a page that is through says so whichever way it is left', (
    tester,
  ) async {
    for (final leave in <Future<void> Function()>[
      () => tester.tap(find.byType(BackButton)),
      tester.binding.handlePopRoute,
      () async => backToTabs(tester.element(find.text('page'))),
      () async => closePage<bool>(tester.element(find.text('page'))),
      () async => closePageOf<bool>(tester.element(find.text('page'))),
    ]) {
      expect(await closedWith(tester, page(isDone: true), leave), isTrue);
      expect(await closedWith(tester, page(isDone: false), leave), isNull);
    }
  });

  testWidgets('an answer goes before that', (tester) async {
    final result = await closedWith(
      tester,
      page(isDone: true),
      () async => closePage(tester.element(find.text('page')), false),
    );
    expect(result, isFalse);
  });

  testWidgets('nobody waits for an answer', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: Scaffold()));
    final below = tester.element(find.byType(Scaffold));
    openPage<void>(below, page(isDone: true)).ignore();
    await tester.pumpAndSettle();
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(find.text('page'), findsNothing);
  });

  testWidgets('the last word takes the place of the one before', (
    tester,
  ) async {
    await tester.pumpWidget(const MaterialApp(home: Text('first')));
    for (final word in ['a word', 'another word']) {
      openOverFirstPage<void>(
        tester.element(find.byType(Text)),
        Scaffold(body: Text(word)),
        stays: true,
      ).ignore();
      await tester.pumpAndSettle();
    }
    expect(find.text('another word'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('first'), findsOneWidget);
  });

  group('a page that waited', () {
    /// Opens a page for each of [pages] on top of the one before, beginning at
    /// the one called [top].
    Future<void> openOver(
      WidgetTester tester,
      String top,
      List<String> pages,
    ) async {
      for (final page in pages) {
        openPage<void>(
          tester.element(find.text(top)),
          Scaffold(body: Text(page)),
        ).ignore();
        await tester.pumpAndSettle();
        top = page;
      }
    }

    /// The same above a new first page, which is called "first".
    Future<void> open(WidgetTester tester, List<String> pages) async {
      await tester.pumpWidget(
        MaterialApp(
          key: UniqueKey(),
          home: const Scaffold(body: Text('first')),
        ),
      );
      await openOver(tester, 'first', pages);
    }

    /// All pages, from the one on top down to the first, by going back.
    Future<List<String>> pages(WidgetTester tester) async {
      final found = <String>[];
      // It would go on for ever where the first is gone.
      while (found.lastOrNull != 'first' && found.length < 9) {
        await tester.pumpAndSettle();
        found.add(tester.widget<Text>(find.byType(Text)).data!);
        if (found.last != 'first') await tester.binding.handlePopRoute();
      }
      return found;
    }

    BuildContext around(WidgetTester tester, String page) =>
        tester.element(find.text(page, skipOffstage: false));

    const next = Scaffold(body: Text('next'));

    testWidgets('goes on in its own place', (tester) async {
      await open(tester, ['below', 'page']);
      replacePageOf(around(tester, 'page'), next);
      expect(await pages(tester), ['next', 'below', 'first']);
      // The user has opened something else meanwhile.
      await open(tester, ['below', 'page', 'other', 'another']);
      replacePageOf(around(tester, 'page'), next);
      expect(await pages(tester), [
        'another',
        'other',
        'next',
        'below',
        'first',
      ]);
    });

    testWidgets('goes on in place of all that led to it', (tester) async {
      await open(tester, ['below', 'page']);
      replacePageOf(around(tester, 'page'), next, overFirst: true);
      expect(await pages(tester), ['next', 'first']);
      await open(tester, ['lowest', 'below', 'page', 'other', 'another']);
      replacePageOf(around(tester, 'page'), next, overFirst: true);
      expect(await pages(tester), ['another', 'other', 'next', 'first']);
      await open(tester, ['page', 'other']);
      replacePageOf(around(tester, 'page'), next, overFirst: true);
      expect(await pages(tester), ['other', 'next', 'first']);
    });

    testWidgets('closes with all that led to it', (tester) async {
      await open(tester, ['below', 'page']);
      backToTabsFrom(around(tester, 'page'));
      expect(await pages(tester), ['first']);
      await open(tester, ['lowest', 'below', 'page', 'other', 'another']);
      backToTabsFrom(around(tester, 'page'));
      expect(await pages(tester), ['another', 'other', 'first']);
      await open(tester, ['page', 'other']);
      backToTabsFrom(around(tester, 'page'));
      expect(await pages(tester), ['other', 'first']);
    });

    testWidgets('leaves the last word about what is over', (tester) async {
      Future<void> through(
        void Function(BuildContext page) goOn, {
        required List<String> pagesAbove,
        List<String> instead = const [],
      }) async {
        await open(tester, []);
        openOverFirstPage<void>(
          around(tester, 'first'),
          const Scaffold(body: Text('over')),
          stays: true,
        ).ignore();
        await tester.pumpAndSettle();
        await openOver(tester, 'over', ['below', 'page', ...pagesAbove]);
        goOn(around(tester, 'page'));
        expect(await pages(tester), [
          ...pagesAbove,
          ...instead,
          'over',
          'first',
        ]);
      }

      for (final pagesAbove in [
        <String>[],
        ['other'],
      ]) {
        await through(backToTabsFrom, pagesAbove: pagesAbove);
        await through(
          (page) => replacePageOf<void>(page, next, overFirst: true),
          pagesAbove: pagesAbove,
          instead: ['next'],
        );
      }
    });

    testWidgets('closes what is between it and another one', (tester) async {
      await open(tester, ['below', 'one', 'between', 'page']);
      backToPage(around(tester, 'one'), from: around(tester, 'page'));
      expect(await pages(tester), ['one', 'below', 'first']);
      await open(tester, [
        'below',
        'one',
        'between',
        'page',
        'other',
        'another',
      ]);
      backToPage(around(tester, 'one'), from: around(tester, 'page'));
      expect(await pages(tester), [
        'another',
        'other',
        'one',
        'below',
        'first',
      ]);
      // Without that it is over with everything.
      await open(tester, ['below', 'one', 'between', 'page', 'other']);
      backToPage(around(tester, 'one'));
      expect(await pages(tester), ['one', 'below', 'first']);
    });

    testWidgets('says when the next one closes', (tester) async {
      for (final pagesAbove in [
        <String>[],
        ['other'],
      ]) {
        for (final overFirst in [false, true]) {
          await open(tester, ['page', ...pagesAbove]);
          String? result;
          replacePageOf<String>(
            around(tester, 'page'),
            next,
            overFirst: overFirst,
          ).then((value) => result = value).ignore();
          await tester.pumpAndSettle();
          for (final _ in pagesAbove) {
            await tester.binding.handlePopRoute();
            await tester.pumpAndSettle();
          }
          expect(result, isNull);
          closePage(around(tester, 'next'), 'done');
          await tester.pumpAndSettle();
          expect(result, 'done');
        }
      }
    });

    testWidgets('stays when it is the first', (tester) async {
      await open(tester, ['other']);
      backToTabsFrom(around(tester, 'first'));
      expect(await pages(tester), ['other', 'first']);
    });

    testWidgets('does nothing any more once it is closed', (tester) async {
      for (final goOn in <void Function(BuildContext)>[
        (page) => replacePageOf<void>(page, next),
        (page) => replacePageOf<void>(page, next, overFirst: true),
        (page) => backToPage(around(tester, 'first'), from: page),
        backToTabsFrom,
        closePageOf<void>,
      ]) {
        await open(tester, ['below', 'page']);
        final page = around(tester, 'page');
        closePage<void>(page);
        // It is still moving out.
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(page.mounted, isTrue);
        goOn(page);
        expect(await pages(tester), ['below', 'first']);
      }
    });
  });
}
