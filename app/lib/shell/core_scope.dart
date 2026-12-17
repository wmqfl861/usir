// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';

/// Hands the core library to the widgets below. The start-up code decides
/// which one: the real core from `UsirApp.open` in `main.dart`, the mock
/// core (`core_api/mock/`) in tests.
class CoreScope extends InheritedWidget {
  const CoreScope({super.key, required this.core, required super.child});

  /// The opened core library.
  final UsirApp core;

  /// The core library of the nearest [CoreScope].
  static UsirApp of(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<CoreScope>();
    assert(scope != null, 'no CoreScope above this widget');
    return scope!.core;
  }

  @override
  bool updateShouldNotify(CoreScope oldWidget) =>
      !identical(core, oldWidget.core);
}
