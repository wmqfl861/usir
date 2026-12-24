// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../platform/updates.dart';

/// Hands the pages below the updates of the app itself. Only the Android app
/// from the website brings its own; a store updates every other.
class UpdatesScope extends InheritedWidget {
  const UpdatesScope({super.key, required this.updates, required super.child});

  /// The updates; null in an app that a store updates, and until they are
  /// there.
  final AppUpdates? updates;

  /// The updates of the app; null in one that a store updates, and until they
  /// are there: then the pages do not speak of them.
  static AppUpdates? of(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<UpdatesScope>();
    assert(scope != null, 'no UpdatesScope above this widget');
    return scope!.updates;
  }

  @override
  bool updateShouldNotify(UpdatesScope oldWidget) =>
      !identical(updates, oldWidget.updates);
}
