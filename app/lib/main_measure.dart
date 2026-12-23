// SPDX-License-Identifier: AGPL-3.0-only

// The measuring app, for testers: how well phones reach the servers from their
// networks, and how fast they are with years of messages. It starts on the
// measuring pages instead of the tabs:
//
//   flutter run -t lib/main_measure.dart \
//     --dart-define=USIR_MEASURE_SERVER=https://...

import 'dart:io';

import 'package:flutter/foundation.dart' show kReleaseMode;
import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';

import 'features/measure/measure_kit.dart';
import 'features/measure/measure_page.dart';
import 'main.dart' show openCore;
import 'platform/data_directory.dart';
import 'platform/phone_services.dart';
import 'shell/start_up.dart';
import 'shell/uncaught_errors.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  if (kReleaseMode) logErrorsWithoutTheirTexts();
  final kit = MeasureKit(
    directory: Directory('${await coreDataDirectory()}/measurements'),
    cache: await getApplicationCacheDirectory(),
  );
  runApp(
    StartUp(
      open: openCore,
      system: PhoneServices(),
      home: MeasurePage(kit: kit),
    ),
  );
}
