// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../platform/updates.dart';
import '../../shell/navigation.dart';
import '../../shell/updates_scope.dart';
import 'update_page.dart';

/// Asks the user for the update when the app is too old to go on with: once
/// after every start, as soon as nothing else is in front of [child].
class UpdateFirst extends StatefulWidget {
  const UpdateFirst({super.key, required this.child});

  /// The first page.
  final Widget child;

  @override
  State<UpdateFirst> createState() => _UpdateFirstState();
}

class _UpdateFirstState extends State<UpdateFirst> {
  AppUpdates? _updates;
  bool _isOpen = false;

  /// The version that the user has put off since the app started.
  String? _putOff;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final updates = UpdatesScope.of(context);
    if (!identical(updates, _updates)) {
      _updates?.newest.removeListener(_show);
      _updates = updates?..newest.addListener(_show);
    }
    // What was in front of the page may have closed.
    if (ModalRoute.isCurrentOf(context) ?? true) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _show());
    }
  }

  @override
  void dispose() {
    _updates?.newest.removeListener(_show);
    super.dispose();
  }

  Future<void> _show() async {
    if (!mounted || _isOpen) return;
    final newest = _updates?.newest.value;
    if (newest == null || !newest.mandatory) return;
    if (newest.versionName == _putOff) return;
    if (ModalRoute.of(context)?.isCurrent == false) return;
    _isOpen = true;
    await openPage<void>(
      context,
      const UpdatePage(comesFirst: true),
      modal: true,
    );
    _isOpen = false;
    _putOff = newest.versionName;
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
