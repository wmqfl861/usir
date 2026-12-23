// SPDX-License-Identifier: AGPL-3.0-only

// The test of the long list alone, for measuring on a phone how smoothly a
// conversation of ten thousand messages scrolls:
//
//   flutter run --profile -t lib/main_scroll_test.dart
//
// Release builds start with main.dart and contain nothing of this.

import 'package:material_ui/material_ui.dart';

import 'core_api/demo/demo_core.dart';
import 'core_api/mock/throwing_core.dart';
import 'features/conversation/scroll_test/scroll_test_page.dart';
import 'shell/usir_shell.dart';

void main() {
  installThrowingCore();
  runApp(UsirShell(core: demoCore(), home: const ScrollTestPage()));
}
