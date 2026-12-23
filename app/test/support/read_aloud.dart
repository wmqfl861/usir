// SPDX-License-Identifier: AGPL-3.0-only

// What screen readers find on a page.

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';

/// The names of what is on the screen, in the order in which screen readers
/// go through it. What they say as one is one text with several lines.
List<String> readAloud(WidgetTester tester) => [
  for (final node in tester.semantics.simulatedAccessibilityTraversal())
    if (_labelOf(node) case final label when label.isNotEmpty) label,
];

/// What screen readers say when the page opens.
List<String> namesOfPage(WidgetTester tester) =>
    _labelsWith((flags) => flags.namesRoute);

/// What screen readers say as soon as it is there, wherever the user is.
List<String> announced(WidgetTester tester) =>
    _labelsWith((flags) => flags.isLiveRegion);

/// The parts of what is called [label] that screen readers say letter by
/// letter.
List<String> spelledIn(WidgetTester tester, String label) {
  final data = find.semantics
      .byPredicate((node) => _labelOf(node) == label)
      .evaluate()
      .first
      .getSemanticsData();
  return [
    for (final attribute in data.attributedLabel.attributes)
      if (attribute is SpellOutStringAttribute)
        attribute.range.textInside(label),
  ];
}

List<String> _labelsWith(bool Function(SemanticsFlags flags) has) => [
  for (final node
      in find.semantics
          .byPredicate(
            (node) =>
                !node.isMergedIntoParent &&
                has(node.getSemanticsData().flagsCollection),
          )
          .evaluate())
    if (_labelOf(node) case final label when label.isNotEmpty) label,
];

String _labelOf(SemanticsNode node) => node.getSemanticsData().label;
