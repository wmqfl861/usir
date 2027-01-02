// SPDX-License-Identifier: AGPL-3.0-only

// The measuring app, for testers: how well phones reach the servers from their
// networks, how fast they are with years of messages, and whether they hear
// of new ones while the app is closed. It starts on the measuring pages
// instead of the tabs:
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
import 'platform/push.dart';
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
      open: () async {
        final core = await openCore();
        // iOS has to wait for it, as openPush() in main.dart says.
        if (Platform.isAndroid) kit.startPush = () => PhonePush(core);
        return core;
      },
      system: PhoneServices(),
      home: MeasurePage(kit: kit),
    ),
  );
}
