// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/updates.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/platform/updates.dart';

/// A version that is newer than the app.
AppUpdate newerVersion({bool mandatory = false, int? needsSdk}) => AppUpdate(
  versionName: '1.2.0',
  notes: const {
    'zh-Hans': '群文件可以按名字找了\n修好了几处断线的问题\n',
    'en': 'Find files of a group by their name\nFixes for lost connections\n',
  },
  size: BigInt.from(47395635),
  publishedAtMs: DateTime(2026, 6, 20, 12).millisecondsSinceEpoch,
  mandatory: mandatory,
  needsSdk: needsSdk,
);

/// The updates of an app from the website. It knows of [newest], by default of
/// none.
class FakeUpdates implements AppUpdates {
  FakeUpdates([AppUpdate? newest])
    : newest = ValueNotifier(newest),
      published = newest;

  @override
  final ValueNotifier<AppUpdate?> newest;

  @override
  final ValueNotifier<double?> progress = ValueNotifier(null);

  /// What the website has.
  AppUpdate? published;

  /// The website has [version] now, and the app has seen it by itself.
  void publish(AppUpdate version) => newest.value = published = version;

  /// What [look] fails with, if it does.
  UsirError? problem;

  /// How often the app has asked the website for the user.
  int looks = 0;

  /// How often the version was downloaded.
  int downloads = 0;

  /// Whether the phone opens what installs the version.
  bool opensInstaller = true;

  /// How often it was to do so.
  int installs = 0;

  bool _isHere = false;
  Completer<void>? _coming;

  @override
  Future<AppUpdate?> look() async {
    looks++;
    await null;
    if (problem case final problem?) throw problem;
    return newest.value = published;
  }

  @override
  Future<bool> update() async {
    if (!_isHere) await _download();
    installs++;
    return opensInstaller;
  }

  Future<void> _download() async {
    downloads++;
    progress.value = 0;
    try {
      await (_coming = Completer()).future;
      _isHere = true;
    } finally {
      progress.value = null;
    }
  }

  /// All of the version has come.
  void finish() => _coming!.complete();

  /// The download ends with [error].
  void fail(UsirError error) => _coming!.completeError(error);

  @override
  void cancel() => fail(MockErrors.cancelled);

  @override
  void dispose() {
    newest.dispose();
    progress.dispose();
  }
}
