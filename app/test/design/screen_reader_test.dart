// SPDX-License-Identifier: AGPL-3.0-only

// What screen readers say about the components. That a page has a name for
// them, `pageGolden` checks.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/in_app.dart';
import '../support/read_aloud.dart';

void main() {
  testWidgets('a text below some rows comes after them', (tester) async {
    await pumpInApp(
      tester,
      UsirPage(
        title: 'Title',
        children: [
          Section(
            title: 'Heading',
            footer: 'What the rows do.',
            children: [
              SectionRow(title: 'First', value: '1', onTap: () {}),
              const SectionRow(title: 'Second', subtitle: 'About it.'),
            ],
          ),
          Column(
            children: [
              const Text('Before the button.'),
              UsirButton(label: 'Button', onPressed: () {}),
              const Text('After it.'),
            ],
          ),
        ],
      ),
    );
    expect(readAloud(tester), [
      'Title',
      'Heading',
      'First\n1',
      'Second\nAbout it.',
      'What the rows do.',
      'Before the button.',
      'Button',
      'After it.',
    ]);
  });

  testWidgets('a code is said letter by letter', (tester) async {
    await pumpInApp(
      tester,
      const Section(
        children: [
          SectionRow(title: 'This phone', subtitle: 'JLAFKJWSCS', isCode: true),
          SectionRow(title: 'Name', subtitle: 'Pixel 9'),
        ],
      ),
    );
    expect(spelledIn(tester, 'This phone\nJLAFKJWSCS'), ['JLAFKJWSCS']);
    expect(spelledIn(tester, 'Name\nPixel 9'), isEmpty);
  });

  testWidgets('a title that comes later is said as well', (tester) async {
    Future<void> show(String title) => pumpInApp(
      tester,
      UsirPage.custom(title: title, body: const SizedBox.shrink()),
    );

    await show('');
    expect(announced(tester), isEmpty);
    await show('Ada');
    expect(announced(tester), ['Ada']);

    // One that is there from the start, the phone says by itself.
    await tester.pumpWidget(const SizedBox.shrink());
    await show('Ada');
    expect(namesOfPage(tester), ['Ada']);
    expect(announced(tester), isEmpty);
  });

  testWidgets('a field keeps the name that stands in it', (tester) async {
    final typed = TextEditingController();
    addTearDown(typed.dispose);
    await pumpInApp(
      tester,
      HintedField(
        hint: 'Search',
        controller: typed,
        hasIcon: true,
        field: (hint) => TextField(
          controller: typed,
          decoration: InputDecoration(
            hintText: hint,
            prefixIcon: const Icon(Icons.search),
          ),
        ),
      ),
    );
    for (final text in ['', ' ', 'hills', '']) {
      typed.text = text;
      await tester.pumpAndSettle();
      expect(
        tester.semantics.simulatedAccessibilityTraversal().single,
        isSemantics(label: 'Search', value: text, isTextField: true),
        reason: '"$text"',
      );
    }
  });

  testWidgets('progress is said when it begins, and not each number', (
    tester,
  ) async {
    Future<void> show(String label, double value, String detail) => pumpInApp(
      tester,
      ProgressLine(label: label, value: value, detail: detail),
    );

    await show('Copying', 0.1, '1 of 10');
    expect(announced(tester), ['Copying']);
    await show('Copying', 0.2, '2 of 10');
    // Only another label is said again.
    expect(announced(tester), ['Copying']);
    expect(
      tester.semantics.simulatedAccessibilityTraversal().single,
      isSemantics(label: 'Copying', value: '20', hint: '2 of 10'),
    );
  });
}
