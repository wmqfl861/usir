// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../design/design.dart';
import '../features/common/common.dart';
import 'system_services.dart';

/// Opens the app's page in the settings of the phone, where the user gives it
/// a permission that it lacks. Says where to look when that does not open.
class PhoneSettingsButton extends StatelessWidget {
  const PhoneSettingsButton({super.key, this.rank = ButtonRank.secondary});

  final ButtonRank rank;

  static Future<void> _open(BuildContext context) async {
    final opened = await SystemScope.of(context).openAppSettings();
    if (opened || !context.mounted) return;
    toast(context, CommonLocalizations.of(context).commonNoSettings);
  }

  @override
  Widget build(BuildContext context) => UsirButton(
    label: CommonLocalizations.of(context).commonOpenSettings,
    rank: rank,
    expand: false,
    onPressed: () => _open(context),
  );
}
