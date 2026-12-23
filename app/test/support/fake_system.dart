// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/shell/system_services.dart';

/// A phone that has everything, and remembers what the app asked it for.
class FakeSystem implements SystemServices {
  /// Whether anything opens web pages.
  bool hasBrowser = true;

  /// The addresses that were opened in the browser, the latest last.
  final List<String> opened = [];

  /// Whether the screen is hidden from screenshots now.
  bool screenHidden = false;

  /// What hiding the screen waits for, if anything.
  Completer<void>? holdHide;

  @override
  Future<bool> openInBrowser(String url) async {
    if (hasBrowser) opened.add(url);
    return hasBrowser;
  }

  @override
  Future<void> hideScreen({required bool hide}) async {
    await holdHide?.future;
    screenHidden = hide;
  }
}

/// The [FakeSystem] that the app runs on.
FakeSystem systemOf(WidgetTester tester) =>
    tester.widget<SystemScope>(find.byType(SystemScope)).system as FakeSystem;
