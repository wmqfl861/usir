// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/error.dart';
import '../core_api/generated/api/task.dart';
import '../core_api/generated/api/updates.dart';

/// Whether this is the Android app that people get from the website, which
/// brings its own updates (app/README.md). A store updates its own app, and
/// lets none do that itself: there the app has neither the permission to
/// install updates nor the code that looks for them.
const isFromWebsite = bool.fromEnvironment('USIR_WEBSITE');

/// New versions of the app: it looks for them on the website once a day, brings
/// one when the user wants it, and has the phone install it. The native half
/// is UpdateChannel.kt.
class AppUpdates {
  AppUpdates._(this._api) {
    _newer = _api.newer().listen((newest) => _newest.value = newest);
    _lookIfDue();
    _lifecycle = AppLifecycleListener(onResume: _lookIfDue);
  }

  /// Starts to look. Fails in an app that is not [isFromWebsite].
  static Future<AppUpdates> start(UsirApp core) async {
    final app = (await _system.invokeMapMethod<String, int>('installed'))!;
    final installed = InstalledApp(
      versionCode: BigInt.from(app['versionCode']!),
      sdk: app['sdk']!,
    );
    return AppUpdates._(await core.updates(installed: installed));
  }

  static const _system = MethodChannel('org.usir.app/updates');

  final UpdatesApi _api;
  final _newest = ValueNotifier<AppUpdate?>(null);
  final _progress = ValueNotifier<double?>(null);
  late final StreamSubscription<AppUpdate?> _newer;
  late final AppLifecycleListener _lifecycle;
  TaskHandle? _download;
  Future<void>? _comes;

  /// The newest version, while it is newer than the app. Pages show its notes
  /// in the language of the app, or in English.
  ValueListenable<AppUpdate?> get newest => _newest;

  /// How much of the newest version has come, from 0 to 1; null while nothing
  /// is on its way.
  ValueListenable<double?> get progress => _progress;

  /// Asks the website now, because the user wants to know, and answers with the
  /// [newest]. Throws [UsirError].
  Future<AppUpdate?> look() async => _newest.value = await _api.look();

  /// Brings the newest version, unless it is here, and has the phone install
  /// it, which asks the user. While it comes, others who call this wait for
  /// the same one.
  ///
  /// Answers whether the phone goes on: false when it has nothing to install
  /// apps with, or when the user has left the app meanwhile; then the next
  /// call does it at once. Throws [UsirError], after [cancel] of the kind
  /// [ErrorKind.cancelled].
  Future<bool> update() async {
    await (_comes ??= _bring().whenComplete(() => _comes = null));
    final path = await _api.package();
    // Android opens nothing for an app that is not in front.
    if (WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed) {
      return false;
    }
    try {
      return (await _system.invokeMethod<bool>('install', path))!;
    } on PlatformException catch (e) {
      // It is the package of the list, and no version of this app. The system
      // would install it all the same.
      throw UsirError(
        kind: ErrorKind.unavailable,
        code: 'USIR_UPDATE_PACKAGE_REFUSED',
        message: 'install the update: ${e.code}',
      );
    }
  }

  /// Stops what [update] brings. What has come stays, and the next one goes on
  /// from there.
  void cancel() => _download?.cancel().ignore();

  Future<void> _bring() async {
    final download = _download = await _api.download();
    final heard = download.progress().listen((now) {
      _progress.value = now.done / now.total!;
    });
    try {
      await download.wait();
    } finally {
      _download = null;
      _progress.value = null;
      await heard.cancel();
      download.dispose();
    }
  }

  // Nobody has asked, so nobody hears of an error.
  void _lookIfDue() => _api.lookIfDue().ignore();

  void dispose() {
    _lifecycle.dispose();
    _newer.cancel();
    _newest.dispose();
    _progress.dispose();
    _api.dispose();
  }
}
