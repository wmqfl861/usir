// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/shell/usir_shell.dart';

/// Shows [child] on a page of the app, without a core library, in Chinese
/// unless [locale] says otherwise.
Future<void> pumpInApp(
  WidgetTester tester,
  Widget child, {
  Locale locale = const Locale('zh'),
}) => tester.pumpWidget(
  UsirFrame(
    locale: locale,
    home: Scaffold(body: child),
  ),
);

/// Runs [body] with the context of a page of the app, for functions that
/// need one to find the texts.
Future<T> withAppContext<T>(
  WidgetTester tester,
  T Function(BuildContext context) body, {
  Locale locale = const Locale('zh'),
}) async {
  late BuildContext found;
  await pumpInApp(
    tester,
    Builder(
      builder: (context) {
        found = context;
        return const SizedBox.shrink();
      },
    ),
    locale: locale,
  );
  return body(found);
}
