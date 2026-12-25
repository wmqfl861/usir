// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import 'core_values.dart';

/// Remembers which phone has got everything from this one, for as long as the
/// app runs. Until that phone has the account, or does not want it any more,
/// everything of the account rests here (`BackupApi.sendToNewPhone`), so the
/// pages say to go on there. The core library forgets it with the app as well.
class AllSent extends StatefulWidget {
  const AllSent({super.key, required this.child});

  /// The pages.
  final Widget child;

  /// Whether the phone that is logging in to the account has everything.
  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_IsAllSent>()?.isSo ?? false;

  /// Notes that the phone [deviceId] has everything now, or with null that
  /// this one is about to send once more.
  static void note(BuildContext context, String? deviceId) =>
      context.findAncestorStateOfType<_AllSentState>()?._note(deviceId);

  @override
  State<AllSent> createState() => _AllSentState();
}

class _AllSentState extends State<AllSent> {
  /// The phone that has everything.
  String? _deviceId;

  void _note(String? deviceId) => setState(() => _deviceId = deviceId);

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) => _IsAllSent(
      isSo: _deviceId != null && session?.newPhone?.deviceId == _deviceId,
      child: widget.child,
    ),
  );
}

class _IsAllSent extends InheritedWidget {
  const _IsAllSent({required this.isSo, required super.child});

  final bool isSo;

  @override
  bool updateShouldNotify(_IsAllSent oldWidget) => isSo != oldWidget.isSo;
}
