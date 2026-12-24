// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'core_harness.dart';

/// A page with a button [above] pixels below its top, from which something
/// takes the lower part of the window away, as the keyboard of a slow phone
/// does that comes up late: at once, or when the page is scrolled.
class _Page extends StatefulWidget {
  const _Page({
    required this.above,
    required this.onTap,
    this.isScrolledFirst = false,
  });

  final double above;
  final VoidCallback onTap;
  final bool isScrolledFirst;

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> with SingleTickerProviderStateMixin {
  late final _keyboard = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 300),
  );

  @override
  void initState() {
    super.initState();
    if (!widget.isScrolledFirst) _keyboard.forward();
  }

  @override
  void dispose() {
    _keyboard.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Directionality(
    textDirection: TextDirection.ltr,
    child: AnimatedBuilder(
      animation: _keyboard,
      builder: (context, page) => Padding(
        padding: EdgeInsets.only(bottom: 400 * _keyboard.value),
        child: page,
      ),
      child: NotificationListener<ScrollStartNotification>(
        onNotification: (_) {
          _keyboard.forward();
          return false;
        },
        child: ListView(
          children: [
            SizedBox(height: widget.above),
            GestureDetector(
              key: const Key('button'),
              behavior: HitTestBehavior.opaque,
              onTap: widget.onTap,
              child: const SizedBox(height: 48),
            ),
          ],
        ),
      ),
    ),
  );
}

void main() {
  testWidgets('a button is tapped that the keyboard pushes out of its page', (
    tester,
  ) async {
    var taps = 0;
    await tester.pumpWidget(_Page(above: 550, onTap: () => taps++));
    final button = find.byKey(const Key('button'));
    expect(button, findsOneWidget);

    await tapWhenFound(tester, button);
    expect(taps, 1);
  });

  testWidgets('and one that the page has not built yet', (tester) async {
    var taps = 0;
    await tester.pumpWidget(_Page(above: 2000, onTap: () => taps++));
    final button = find.byKey(const Key('button'));
    expect(button, findsNothing);

    await tapWhenFound(tester, button);
    expect(taps, 1);
  });

  testWidgets('also when the keyboard comes after the page was scrolled', (
    tester,
  ) async {
    var taps = 0;
    await tester.pumpWidget(
      _Page(above: 580, isScrolledFirst: true, onTap: () => taps++),
    );
    final button = find.byKey(const Key('button'));
    expect(button, findsOneWidget);

    await tapWhenFound(tester, button);
    expect(taps, 1);
  });
}
