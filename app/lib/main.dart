// SPDX-License-Identifier: AGPL-3.0-only

// The app's start-up: load the core library, open it on the app's
// directories and hand it to the shell. Tests start the shell with the
// mock core instead (core_api/mock/).

import 'dart:ui' show PlatformDispatcher;

import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';

import 'core_api/generated/api/app.dart';
import 'core_api/library.dart';
import 'shell/usir_shell.dart';

/// The app's version; release builds pass it with
/// `--dart-define=USIR_APP_VERSION=...`.
const appVersion = String.fromEnvironment(
  'USIR_APP_VERSION',
  defaultValue: '0.0.0',
);

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await loadCoreLibrary();
  runApp(UsirShell(core: await openCore()));
}

/// Opens the core library on the app's data and cache directories.
Future<UsirApp> openCore() async {
  final data = await getApplicationSupportDirectory();
  await data.create(recursive: true);
  final cache = await getApplicationCacheDirectory();
  await cache.create(recursive: true);
  final lifecycle = WidgetsBinding.instance.lifecycleState;
  return UsirApp.open(
    config: AppConfig(
      appVersion: appVersion,
      locale: PlatformDispatcher.instance.locale.toLanguageTag(),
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
