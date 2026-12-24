// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'core_harness.dart';

/// A page with a button at its end, from which something takes the lower
/// part of the window away, as the keyboard of a slow phone does that comes
/// up late.
class _Page extends StatefulWidget {
  const _Page({required this.onTap});

  final VoidCallback onTap;

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> with SingleTickerProviderStateMixin {
  late final _keyboard = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 300),
  )..forward();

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
      child: ListView(
        children: [
          const SizedBox(height: 550),
          GestureDetector(
            key: const Key('button'),
            behavior: HitTestBehavior.opaque,
            onTap: widget.onTap,
            child: const SizedBox(height: 48),
          ),
        ],
      ),
    ),
  );
}

void main() {
  testWidgets('a button is tapped that the keyboard pushes out of its page', (
    tester,
  ) async {
    var taps = 0;
    await tester.pumpWidget(_Page(onTap: () => taps++));
    final button = find.byKey(const Key('button'));
    expect(button, findsOneWidget);

    await tapWhenFound(tester, button);
    expect(taps, 1);
  });
}
