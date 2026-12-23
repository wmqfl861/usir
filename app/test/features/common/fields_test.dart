// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/features/common/common.dart';

import '../../support/in_app.dart';

void main() {
  testWidgets('a secret is hidden until the user asks', (tester) async {
    final controller = TextEditingController();
    addTearDown(controller.dispose);
    await pumpInApp(
      tester,
      SecretField(controller: controller, label: 'secret'),
    );
    await tester.enterText(find.byType(TextField), 'correct horse');
    EditableText field() => tester.widget(find.byType(EditableText));
    expect(field().obscureText, isTrue);
    // Neither the keyboard's dictionary nor its suggestions learn it.
    expect(field().autocorrect, isFalse);
    expect(field().enableSuggestions, isFalse);
    expect(field().enableIMEPersonalizedLearning, isFalse);

    await tester.tap(find.byTooltip('显示'));
    await tester.pump();
    expect(field().obscureText, isFalse);
    await tester.tap(find.byTooltip('隐藏'));
    await tester.pump();
    expect(field().obscureText, isTrue);
    expect(controller.text, 'correct horse');
  });

  testWidgets('a code is complete with all its digits', (tester) async {
    final controller = TextEditingController();
    addTearDown(controller.dispose);
    final completed = <String>[];
    await pumpInApp(
      tester,
      CodeField(
        controller: controller,
        label: 'code',
        onCompleted: completed.add,
      ),
    );
    await tester.enterText(find.byType(TextField), '12345');
    expect(completed, isEmpty);
    // Pasted with a space, as some messages have it.
    await tester.enterText(find.byType(TextField), '123 456');
    expect(completed, ['123456']);
    await tester.enterText(find.byType(TextField), '1234567');
    expect(controller.text, '123456');
  });

  testWidgets('a tap copies the value of a row', (tester) async {
    String? clipboard;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          clipboard = (call.arguments as Map)['text'] as String;
        }
        return null;
      },
    );
    await pumpInApp(
      tester,
      const CopyRow(title: 'ID', value: '@me:usir.example'),
    );
    await tester.tap(find.byType(CopyRow));
    await tester.pump();
    expect(clipboard, '@me:usir.example');
    expect(find.text('已复制'), findsOneWidget);
  });
}
