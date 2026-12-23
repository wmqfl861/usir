// SPDX-License-Identifier: AGPL-3.0-only

// Every colour stands out from what it lies on (WCAG 2.2, level AA): 4.5 : 1
// for text, 3 : 1 for icons and the outlines of what can be tapped.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/readable_text.dart';

void main() {
  for (final (name, colors) in [
    ('light', UsirColors.light),
    ('dark', UsirColors.dark),
  ]) {
    group('the $name colours', () {
      test('have readable texts', () {
        final backgrounds = {
          'page': colors.page,
          'surface': colors.surface,
          'ownBubble': colors.ownBubble,
          'peerBubble': colors.peerBubble,
          for (final tone in Tone.values) '$tone panel': tone.panel(colors),
        };
        final pairs = {
          for (final MapEntry(key: where, value: background)
              in backgrounds.entries) ...{
            'text on $where': (colors.text, background),
            'muted on $where': (colors.muted, background),
          },
          for (final where in ['page', 'surface']) ...{
            'accent on $where': (colors.accent, backgrounds[where]!),
            'danger on $where': (colors.danger, backgrounds[where]!),
            'warning on $where': (colors.warning, backgrounds[where]!),
            'success on $where': (colors.success, backgrounds[where]!),
          },
          for (final tone in Tone.values) ...{
            '$tone on its panel': (tone.ink(colors), tone.panel(colors)),
            // The buttons on a notice.
            'accent on $tone panel': (colors.accent, tone.panel(colors)),
          },
          'onAccent on accent': (colors.onAccent, colors.accent),
          'onDanger on danger': (colors.onDanger, colors.danger),
          'onBadge on badge': (colors.onBadge, colors.badge),
          // A quiet badge and a tag without a tone.
          'surface on muted': (colors.surface, colors.muted),
          'muted on line': (colors.muted, colors.line),
        };
        expect(_faint(pairs, 4.5), isEmpty);
      });

      test('have visible outlines and icons', () {
        final pairs = {
          'outline on page': (colors.outline, colors.page),
          'outline on surface': (colors.outline, colors.surface),
        };
        expect(_faint(pairs, 3), isEmpty);
      });
    });
  }

  test('the letters of avatars are readable', () {
    final pairs = {
      for (final (index, ink) in Avatar.inks.indexed)
        'white on ink $index': (Colors.white, ink),
    };
    expect(_faint(pairs, 4.5), isEmpty);
  });
}

/// The [pairs] of a colour and its background with less contrast than
/// [least].
List<String> _faint(Map<String, (Color, Color)> pairs, double least) => [
  for (final MapEntry(key: name, value: (ink, background)) in pairs.entries)
    if (contrast(ink, background) case final found when found < least)
      '$name: ${found.toStringAsFixed(2)} : 1',
];
