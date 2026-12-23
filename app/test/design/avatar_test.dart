// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/in_app.dart';

void main() {
  testWidgets('an avatar shows the first letter a reader sees', (tester) async {
    for (final (name, letter) in [
      ('林小满', '林'),
      ('  ada', 'A'),
      // One picture of several characters.
      ('👩‍🚀 Mars', '👩‍🚀'),
      ('e\u0301lan', 'E\u0301'),
    ]) {
      await pumpInApp(tester, Avatar(id: 'x', name: name));
      expect(find.text(letter), findsOneWidget, reason: name);
    }
  });

  testWidgets('without a name it shows a picture', (tester) async {
    for (final name in [null, '', '  ']) {
      await pumpInApp(tester, Avatar(id: 'x', name: name));
      expect(find.byIcon(Icons.person), findsOneWidget, reason: '$name');
    }
  });

  test('the colour of an account never changes', () {
    // Written down, so that a change of the calculation shows: people know
    // each other by these colours.
    expect(
      [
        for (final id in ['', 'a', '@lin:usir.example', '@林:usir.example'])
          Avatar.inks.indexOf(Avatar.inkOf(id)),
      ],
      [5, 4, 3, 5],
    );
  });
}
