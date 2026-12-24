// SPDX-License-Identifier: AGPL-3.0-only

// The app on the mock core with the demo data, for working on its pages
// without servers and without building the core library. What the phone does
// for the pages it really does: files, the camera, voice messages.
//
//   flutter run -t lib/main_mock.dart
//
// Release builds start with main.dart and contain nothing of this.

import 'package:material_ui/material_ui.dart';

import 'core_api/demo/demo_core.dart';
import 'core_api/mock/throwing_core.dart';
import 'design/design.dart';
import 'platform/phone_services.dart';
import 'shell/usir_shell.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  useWholeScreen();
  installThrowingCore();
  runApp(UsirShell(core: demoCore(), system: PhoneServices()));
}
