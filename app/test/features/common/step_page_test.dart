// SPDX-License-Identifier: AGPL-3.0-only

// A page that asks for one thing. What it looks like, the tests of the pages
// check.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';

import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';
import '../../support/read_aloud.dart';

/// A page that changes in its place.
class _Page extends StatelessWidget {
  const _Page(this.shown);

  final ValueNotifier<Widget> shown;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: shown,
    builder: (context, page, _) => page,
  );
}

void main() {
  /// Opens a page that shows [page] first.
  Future<ValueNotifier<Widget>> open(WidgetTester tester, Widget page) async {
    final shown = ValueNotifier(page);
    addTearDown(shown.dispose);
    await pumpPage(tester, MockUsirApp(), _Page(shown));
    return shown;
  }

  testWidgets('is read from the top down', (tester) async {
    await open(
      tester,
      StepPage(
        step: (2, 4),
        heading: 'Heading',
        intro: 'What it is for.',
        actions: [UsirButton(label: 'Go on', onPressed: () {})],
        children: [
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
      '返回',
      '第 2 步，共 4 步',
      'Heading',
      'What it is for.',
      'Before the button.',
      'Button',
      'After it.',
      'Go on',
    ]);
    expect(namesOfPage(tester), ['Heading']);
    // The phone says it by itself.
    expect(announced(tester), isEmpty);
  });

  testWidgets('says its heading when it takes the place of another one', (
    tester,
  ) async {
    StepPage page(String heading) => StepPage(
      heading: heading,
      children: const [SizedBox(height: 2000), Text('The end')],
    );

    final shown = await open(tester, page('First'));
    Finder scrolls() => find.byType(CustomScrollView);
    await tester.drag(scrolls(), const Offset(0, -800));
    await settle(tester);
    expect(find.text('First'), findsNothing);

    // It starts at the top, too.
    shown.value = page('Second');
    await settle(tester);
    expect(find.text('Second'), findsOneWidget);
    expect(announced(tester), ['Second']);

    // The same goes for one with a widget of its own.
    shown.value = Builder(builder: (context) => page('Third'));
    await settle(tester);
    expect(announced(tester), ['Third']);
  });

  testWidgets('stays where it is while the heading is the same', (
    tester,
  ) async {
    StepPage page(String intro) => StepPage(
      heading: 'Heading',
      intro: intro,
      children: const [SizedBox(height: 2000), Text('The end')],
    );

    final shown = await open(tester, page('Before'));
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -800));
    await settle(tester);
    final position = listsOnScreen(tester).single.position;
    final at = position.pixels;
    expect(at, greaterThan(0));

    shown.value = page('After');
    await settle(tester);
    expect(position.pixels, at);
  });
}
