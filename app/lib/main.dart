// SPDX-License-Identifier: AGPL-3.0-only

// The app's start-up: load the core library, open it on the app's
// directories and hand it to the shell. main_mock.dart starts the app on the
// mock core instead.

import 'dart:async' show unawaited;
import 'dart:io' show Platform;
import 'dart:ui' show PlatformDispatcher;

import 'package:flutter/foundation.dart' show kReleaseMode;
import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';

import 'core_api/generated/api/app.dart';
import 'core_api/library.dart';
import 'platform/background.dart';
import 'platform/data_directory.dart';
import 'platform/network.dart';
import 'platform/phone_services.dart';
import 'platform/push.dart';
import 'platform/updates.dart';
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
  runApp(
    StartUp(
      open: () async {
        final core = await openCore();
        openPush(core);
        if (isFromWebsite) unawaited(AppUpdates.start(core));
        return core;
      },
      system: PhoneServices(),
    ),
  );
}

/// Loads the core library, opens it on the app's data and cache directories
/// and lets it know which network the phone uses and when the system suspends
/// the app.
Future<UsirApp> openCore() async {
  await loadCoreLibrary();
  final data = await coreDataDirectory();
  final cache = await getApplicationCacheDirectory();
  await cache.create(recursive: true);
  final lifecycle = WidgetsBinding.instance.lifecycleState;
  final core = await UsirApp.open(
    config: AppConfig(
      appVersion: appVersion,
      locale: languageTag(chooseLocale(PlatformDispatcher.instance.locales)),
    ),
    host: HostServices(
      dataDir: data,
      cacheDir: cache.path,
      foreground: lifecycle == null || lifecycle == AppLifecycleState.resumed,
      network: NetworkKind.unknown,
    ),
  );
  phoneNetwork().listen((network) => core.setNetwork(network: network));
  restBeforeSuspension(core);
  return core;
}

/// Has pushes come to [core]; null where that cannot be yet: on iOS it comes
/// with the developer account.
PhonePush? openPush(UsirApp core) =>
    Platform.isAndroid ? PhonePush(core) : null;
