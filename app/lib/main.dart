// SPDX-License-Identifier: AGPL-3.0-only

// The app's start-up: load the core library, open it on the app's
// directories and hand it to the shell. main_mock.dart starts the app on the
// mock core instead.

import 'dart:ui' show PlatformDispatcher;

import 'package:flutter/foundation.dart' show kReleaseMode;
import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';

import 'core_api/generated/api/app.dart';
import 'core_api/library.dart';
import 'shell/languages.dart';
import 'shell/start_up.dart';
import 'shell/uncaught_errors.dart';

/// The app's version; release builds pass it with
/// `--dart-define=USIR_APP_VERSION=...`.
const appVersion = String.fromEnvironment(
  'USIR_APP_VERSION',
  defaultValue: '0.0.0',
);

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  if (kReleaseMode) logErrorsWithoutTheirTexts();
  runApp(const StartUp(open: openCore));
}

/// Loads the core library and opens it on the app's data and cache
/// directories.
Future<UsirApp> openCore() async {
  await loadCoreLibrary();
  final data = await getApplicationSupportDirectory();
  await data.create(recursive: true);
  final cache = await getApplicationCacheDirectory();
  await cache.create(recursive: true);
  final lifecycle = WidgetsBinding.instance.lifecycleState;
  return UsirApp.open(
    config: AppConfig(
      appVersion: appVersion,
      locale: languageTag(chooseLocale(PlatformDispatcher.instance.locales)),
    ),
    host: HostServices(
      dataDir: data.path,
      cacheDir: cache.path,
      foreground: lifecycle == null || lifecycle == AppLifecycleState.resumed,
      // Network changes come from the platform layer (WP9) through
      // `setNetwork`; until then the core library does not know.
      network: NetworkKind.unknown,
    ),
  );
}
