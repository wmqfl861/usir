// SPDX-License-Identifier: AGPL-3.0-only

// What changes on a page when the phone asks for large text. That nothing
// overflows then, the tests of the pages check, see `pageGolden`.

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../support/page_goldens.dart';

/// Shows [page] on a phone that asks for texts [factor] times as large.
Future<void> _show(
  WidgetTester tester,
  Widget page, {
  double factor = largeText,
  Size size = smallPhone,
}) {
  tester.view
    ..devicePixelRatio = 1
    ..physicalSize = size;
  tester.platformDispatcher.textScaleFactorTestValue = factor;
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearAllTestValues);
  return tester.pumpWidget(
    MaterialApp(
      theme: usirTheme(Brightness.light),
      builder: (context, child) => TextSizes(child: child!),
      home: page,
    ),
  );
}

/// The [text] on the screen.
RenderParagraph _drawn(WidgetTester tester, String text) => tester.renderObject(
  find.descendant(of: find.text(text), matching: find.byType(RichText)),
);

/// A phone that makes small texts grow more, as new versions of Android do.
class _GrowsUnevenly extends TextScaler {
  const _GrowsUnevenly();

  @override
  double scale(double fontSize) => fontSize < 20 ? fontSize * 2 : fontSize + 20;

  @override
  double get textScaleFactor => 2;
}

void main() {
  setUpGoldens();

  test('headings grow less than the text below them', () {
    final sizes = TextSizes.readable(const TextScaler.linear(3));
    expect([12, 14, 17].map((size) => sizes.scale(size.toDouble())), [
      36,
      42,
      51,
    ]);
    // As many pixels as the text, not three times as large.
    expect(sizes.scale(24), 24 + (51 - 17));
    expect(sizes, TextSizes.readable(const TextScaler.linear(3)));
    expect(sizes, isNot(TextSizes.readable(const TextScaler.linear(2))));
  });

  test('keeps the sizes of a phone that knows better', () {
    for (final asked in const <TextScaler>[
      TextScaler.noScaling,
      TextScaler.linear(0.8),
      _GrowsUnevenly(),
    ]) {
      expect(TextSizes.readable(asked), same(asked));
    }
  });

  testWidgets('text is large where few words fit on a line', (tester) async {
    late bool areLarge;
    final page = Builder(
      builder: (context) {
        areLarge = TextSizes.areLarge(context);
        return const SizedBox();
      },
    );
    for (final (width, factor, expected) in [
      (320.0, 1.0, false),
      (360.0, 1.3, false),
      (360.0, 2.0, true),
      (320.0, largeText, true),
      // On a tablet there is room.
      (800.0, largeText, false),
    ]) {
      await _show(tester, page, factor: factor, size: Size(width, 568));
      expect(areLarge, expected, reason: '$width, $factor');
    }
  });

  group('the name of a field stands in it where it fits, else above it:', () {
    const name = 'Email address';
    final inField = find.descendant(
      of: find.byType(TextField),
      matching: find.text(name),
    );

    void check(String kind, Widget Function(TextEditingController) field) =>
        testWidgets(kind, (tester) async {
          final semantics = tester.ensureSemantics();
          final controller = TextEditingController();
          addTearDown(controller.dispose);
          final page = Scaffold(body: field(controller));
          await _show(tester, page, factor: 1);
          expect(inField, findsOneWidget);
          expect(tester.getSemantics(find.byType(EditableText)).label, name);

          await tester.enterText(find.byType(TextField), 'me@example.org');
          await _show(tester, page);
          expect(inField, findsNothing);
          expect(
            tester.getBottomLeft(find.text(name)).dy,
            lessThanOrEqualTo(tester.getTopLeft(find.byType(TextField)).dy),
          );
          // The field keeps what is in it, and screen readers say its name
          // there, once.
          expect(find.text('me@example.org'), findsOneWidget);
          expect(tester.getSemantics(find.byType(EditableText)).label, name);
          expect(find.semantics.byLabel(name), findsOne);

          await tester.enterText(find.byType(TextField), '');
          await tester.pumpAndSettle();
          expect(inField, findsNothing);
          expect(tester.getSemantics(find.byType(EditableText)).label, name);
          semantics.dispose();
        });

    check(
      'its label',
      (controller) => LabeledField(
        label: name,
        field: (label) => TextField(
          controller: controller,
          decoration: InputDecoration(label: label),
        ),
      ),
    );
    check(
      'its hint',
      (controller) => HintedField(
        hint: name,
        controller: controller,
        field: (hint) => TextField(
          controller: controller,
          decoration: InputDecoration(hintText: hint),
        ),
      ),
    );
  });

  testWidgets('only the name of a list row stays next to the picture', (
    tester,
  ) async {
    const row = Scaffold(
      body: ListRow(
        leading: RowIcon(icon: Icons.info_outline),
        title: 'Weekend hikes',
        time: 'Yesterday',
        line: TextSpan(text: 'Shall we meet at the station?'),
        badge: CountBadge(count: 3),
      ),
    );
    final picture = find.byType(RowIcon);
    final name = find.text('Weekend hikes');
    final time = find.text('Yesterday');
    final line = find.text('Shall we meet at the station?', findRichText: true);

    await _show(tester, row, factor: 1);
    for (final text in [name, time, line]) {
      expect(
        tester.getTopLeft(text).dx,
        greaterThan(tester.getTopRight(picture).dx),
      );
    }

    await _show(tester, row);
    expect(
      tester.getTopLeft(name).dx,
      greaterThan(tester.getTopRight(picture).dx),
    );
    for (final text in [time, line]) {
      expect(tester.getTopLeft(text).dx, tester.getTopLeft(picture).dx);
      expect(
        tester.getTopLeft(text).dy,
        greaterThanOrEqualTo(tester.getBottomLeft(name).dy),
      );
    }
  });

  testWidgets('a list row cuts long names, and not what the app says', (
    tester,
  ) async {
    const title = 'No answer to the report from the community of last week';
    const line =
        'The operator of the server has not got around to it so far, '
        'which can take a few days, and longer over the holidays in summer';
    Widget row({required bool whole}) => Scaffold(
      body: ListRow(
        leading: const RowIcon(icon: Icons.info_outline),
        title: title,
        wholeTitle: whole,
        time: 'Yesterday',
        line: const TextSpan(text: line),
        wholeLine: whole,
      ),
    );
    for (final factor in [1.0, 2.0, 3.0]) {
      for (final whole in [true, false]) {
        await _show(
          tester,
          row(whole: whole),
          factor: factor,
          size: Size(smallPhone.width, 2000),
        );
        for (final text in [title, line]) {
          expect(
            _drawn(tester, text).didExceedMaxLines,
            !whole,
            reason: '$text, $factor',
          );
        }
      }
    }
  });

  testWidgets('the text of a notice gets the whole width', (tester) async {
    const page = Scaffold(body: NoticeCard(text: 'No network'));
    final icon = find.byType(Icon);
    final text = find.text('No network');

    await _show(tester, page, factor: 1);
    expect(
      tester.getTopLeft(text).dx,
      greaterThan(tester.getTopRight(icon).dx),
    );

    await _show(tester, page);
    expect(tester.getTopLeft(text).dx, tester.getTopLeft(icon).dx);
    expect(
      tester.getTopLeft(text).dy,
      greaterThan(tester.getBottomLeft(icon).dy),
    );
  });

  testWidgets('a page follows the size also while its colours change', (
    tester,
  ) async {
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.pumpWidget(
      const UsirFrame(
        locale: Locale('en'),
        home: UsirPage(title: 'Chats', children: [Text('Page')]),
      ),
    );
    final text = find.text('Page');
    final before = tester.getSize(text).height;

    // The colours take several frames, and the size comes in one of them.
    tester.platformDispatcher.platformBrightnessTestValue = Brightness.dark;
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    await tester.pump(const Duration(milliseconds: 50));
    expect(tester.getSize(text).height, 2 * before);
  });

  testWidgets('a banner leaves most of the page free', (tester) async {
    const text = 'No network. Messages wait until it is back, then they go.';
    const page = UsirPage(
      title: 'Chats',
      banner: StatusBanner(text: text),
      children: [Text('Page')],
    );
    double size(String text) => _drawn(tester, text).textScaler.scale(10);

    for (final (factor, banner, content) in [
      (1.0, 10.0, 10.0),
      (2.0, 20.0, 20.0),
      (3.0, 20.0, 30.0),
    ]) {
      await _show(tester, page, factor: factor);
      expect(size(text), banner);
      expect(size('Page'), content);
      expect(
        tester.getSize(find.byType(ListView)).height,
        greaterThan(smallPhone.height / 2),
      );
    }
  });

  group('where there is little room', () {
    const lying = Size(568, 320);
    const text =
        'Replacing the key. Encrypted messages wait until that is done';

    testWidgets('a banner gets smaller', (tester) async {
      await _show(
        tester,
        UsirPage(
          title: 'Chats',
          banner: StatusBanner(text: text, onTap: () {}),
          children: const [Text('Page')],
        ),
        size: const Size(320, 420),
      );
      final banner = _drawn(tester, text);
      expect(banner.textScaler.scale(10), inExclusiveRange(12, 20));
      expect(banner.textSize.height, banner.size.height);
      expect(
        tester.getSize(find.byType(StatusBanner)).height,
        lessThan(tester.getSize(find.byType(ListView)).height),
      );
    });

    testWidgets('a banner makes way for the keyboard', (tester) async {
      await _show(
        tester,
        const UsirPage(
          title: 'Chats',
          banner: StatusBanner(text: text),
          children: [TextField()],
        ),
        size: lying,
      );
      expect(find.text(text), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'half a message');
      final focus = FocusManager.instance.primaryFocus;

      tester.view.viewInsets = const FakeViewPadding(bottom: 180);
      await tester.pump();
      expect(find.text(text), findsNothing);
      expect(tester.getTopLeft(find.byType(ListView)).dy, kToolbarHeight);
      expect(FocusManager.instance.primaryFocus, same(focus));

      tester.view.viewInsets = FakeViewPadding.zero;
      await tester.pump();
      expect(find.text(text), findsOneWidget);
      expect(find.text('half a message'), findsOneWidget);
      expect(FocusManager.instance.primaryFocus, same(focus));
    });

    testWidgets('several banners show that there are more', (tester) async {
      const last = 'Its server cannot be reached';
      const page = UsirPage(
        title: 'Walks',
        banner: StatusBanners(
          children: [
            StatusBanner(text: text),
            StatusBanner(text: last),
          ],
        ),
        children: [Text('Page')],
      );
      double endOfBanners() => tester.getTopLeft(find.byType(ListView)).dy;
      double end(String text) => tester.getBottomLeft(find.text(text)).dy;

      await _show(tester, page, factor: 1);
      expect(end(last), lessThan(endOfBanners()));

      await _show(tester, page);
      expect(end(text), lessThan(endOfBanners()));
      expect(tester.getTopLeft(find.text(last)).dy, lessThan(endOfBanners()));
      expect(end(last), greaterThan(endOfBanners()));
      await tester.drag(find.text(text), const Offset(0, -300));
      await settle(tester);
      expect(end(last), lessThan(endOfBanners()));
    });
  });
}
