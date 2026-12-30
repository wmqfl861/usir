// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/page_goldens.dart';

const _style = TextStyle(fontFamily: 'Roboto', fontSize: 20);

/// Shows [child] on a phone that asks for texts [factor] times as large, with
/// [width] for it.
Future<void> _show(
  WidgetTester tester,
  Widget child, {
  double width = 200,
  double factor = 3,
}) => tester.pumpWidget(
  MaterialApp(
    builder: (context, page) => MediaQuery(
      data: MediaQuery.of(context)
          .copyWith(textScaler: TextScaler.linear(factor)),
      child: page!,
    ),
    home: Align(
      alignment: Alignment.topLeft,
      child: SizedBox(width: width, child: child),
    ),
  ),
);

RenderParagraph _text(WidgetTester tester) =>
    tester.renderObject(find.byType(RichText));

/// How many times as large as normal the text is.
double _factor(WidgetTester tester) => _text(tester).textScaler.scale(20) / 20;

/// What stands on each line.
List<String> _lines(WidgetTester tester) {
  final paragraph = _text(tester);
  final text = paragraph.text.toPlainText();
  final painter = TextPainter(
    text: paragraph.text,
    textDirection: TextDirection.ltr,
    textScaler: paragraph.textScaler,
    maxLines: paragraph.maxLines,
  )..layout(maxWidth: paragraph.constraints.maxWidth);
  final lines = <String>[];
  for (var start = 0; start < text.length;) {
    final line = painter.getLineBoundary(TextPosition(offset: start));
    lines.add(text.substring(line.start, line.end).trim());
    start = line.end;
  }
  painter.dispose();
  return lines;
}

void main() {
  setUpGoldens();

  testWidgets('is as large as the phone asks where every word fits', (
    tester,
  ) async {
    await _show(tester, const WholeText('Log in now', style: _style));
    expect(_factor(tester), 3);
    expect(_lines(tester), ['Log in', 'now']);
  });

  testWidgets('gets smaller where a word would break', (tester) async {
    await _show(tester, const WholeText('Set a passphrase', style: _style));
    expect(_factor(tester), inExclusiveRange(1, 3));
    expect(_lines(tester), ['Set a', 'passphrase']);
  });

  testWidgets('breaks after a hyphen', (tester) async {
    await _show(tester, const WholeText('Logged-out', style: _style));
    expect(_factor(tester), greaterThan(2));
    expect(_lines(tester), ['Logged-', 'out']);
  });

  testWidgets('breaks Chinese between any two characters', (tester) async {
    await _show(tester, const WholeText('你的新账号好了', style: _style));
    expect(_factor(tester), 3);
    expect(_lines(tester), ['你的新', '账号好', '了']);
    // Latin words in it stay whole.
    await _show(tester, const WholeText('用 passphrase 登录', style: _style));
    expect(_factor(tester), inExclusiveRange(1, 3));
    expect(_lines(tester), contains('passphrase'));
  });

  testWidgets('stays on one line when it has to', (tester) async {
    await _show(
      tester,
      const WholeText('Log in now', style: _style, onOneLine: true),
    );
    expect(_factor(tester), inExclusiveRange(1, 3));
    expect(_lines(tester), ['Log in now']);
  });

  testWidgets('fits in the height when it has to', (tester) async {
    Future<void> show(double height, {bool fitsHeight = true}) => _show(
      tester,
      Align(
        alignment: Alignment.topLeft,
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: height),
          child: WholeText(
            'Log in and go on here',
            style: _style,
            fitsHeight: fitsHeight,
          ),
        ),
      ),
    );
    await show(400);
    expect(_factor(tester), 3);
    await show(140);
    expect(_factor(tester), inExclusiveRange(1, 3));
    expect(_text(tester).textSize.height, inInclusiveRange(100, 140));
    await show(20);
    expect(_factor(tester), 1);

    await show(140, fitsHeight: false);
    expect(_factor(tester), 3);
  });

  testWidgets('is never smaller than on other phones', (tester) async {
    await _show(
      tester,
      const WholeText('passphrase', style: _style),
      width: 60,
    );
    expect(_factor(tester), 1);
    // A phone that asks for small text gets it.
    await _show(
      tester,
      const WholeText('passphrase', style: _style),
      width: 60,
      factor: 0.8,
    );
    expect(_factor(tester), 0.8);
  });

  testWidgets('says how large it is before it is laid out', (tester) async {
    await _show(
      tester,
      const IntrinsicHeight(
        child: Row(
          children: [
            Expanded(child: WholeText('Set a passphrase', style: _style)),
          ],
        ),
      ),
    );
    expect(tester.takeException(), isNull);
    expect(
      tester.getSize(find.byType(IntrinsicHeight)).height,
      _text(tester).size.height,
    );
    // In a dialog it takes only the room it needs.
    await _show(
      tester,
      const AlertDialog(title: WholeText('passphrase', style: _style)),
      width: 300,
    );
    expect(tester.takeException(), isNull);
    expect(_lines(tester), ['passphrase']);
  });
}
