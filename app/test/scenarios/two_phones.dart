// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

/// The app in Chinese on two phones that lie side by side, for the scenarios
/// that need both at once. Each does for the app what its system does.
class TwoPhones {
  TwoPhones(
    this._tester, {
    required UsirApp first,
    required SystemServices firstSystem,
    required UsirApp other,
    required SystemServices otherSystem,
  }) : _phones = [
         UsirShell(core: first, system: firstSystem, locale: _locale),
         UsirShell(core: other, system: otherSystem, locale: _locale),
       ];

  static const _locale = Locale('zh');

  final WidgetTester _tester;
  final List<Widget> _phones;

  /// Puts the first phone on the screen. The other one goes on with its page
  /// meanwhile, but nothing moves on it.
  Future<void> useFirst() => _use(0);

  /// Puts the other phone on the screen, in the same way.
  Future<void> useOther() => _use(1);

  Future<void> _use(int inUse) => _tester.pumpWidget(
    Stack(
      textDirection: TextDirection.ltr,
      fit: StackFit.expand,
      children: [
        for (final (i, phone) in _phones.indexed)
          Offstage(
            offstage: i != inUse,
            child: TickerMode(enabled: i == inUse, child: phone),
          ),
      ],
    ),
  );
}
