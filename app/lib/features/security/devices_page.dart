// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/account_banner.dart';
import '../common/common.dart';
import 'device_page.dart';
import 'l10n/security_localizations.dart';

/// The phones that are logged in to the account: this one, and others that
/// the user can remove.
class DevicesPage extends StatefulWidget {
  const DevicesPage({super.key});

  @override
  State<DevicesPage> createState() => _DevicesPageState();
}

class _DevicesPageState extends State<DevicesPage> {
  final _load = UserAction();
  List<AccountDevice>? _devices;
  UsirApp? _core;
  StreamSubscription<String?>? _newPhones;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final core = CoreScope.of(context);
    if (identical(core, _core)) return;
    _core = core;
    _newPhones?.cancel();
    // The list says nothing when it changes. A phone that begins to log in,
    // or stops, is what somebody who looks at this page waits for.
    _newPhones = core
        .sessionState()
        .map((session) => session.newPhone?.deviceId)
        .distinct()
        .listen((_) => _reload());
  }

  @override
  void dispose() {
    _newPhones?.cancel();
    _load.dispose();
    super.dispose();
  }

  Future<void> _reload() async {
    final security = _core!.security();
    await _load.run(() async {
      final devices = await security.devices();
      if (mounted) setState(() => _devices = devices);
    });
  }

  void _open(AccountDevice device) => openPage<void>(
    context,
    DevicePage(device: device, onRemoved: () => _onRemoved(device)),
  );

  void _onRemoved(AccountDevice device) {
    if (!mounted) return;
    setState(() => _devices = [...?_devices]..remove(device));
    _reload();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _load,
    builder: (context, _) {
      final title = SecurityLocalizations.of(context).securityDevices;
      final devices = _devices;
      if (devices == null) {
        return UsirPage.custom(
          title: title,
          body: switch (_load.error) {
            final error? => PageError(error: error, onRetry: _reload),
            null => const PageLoading(),
          },
        );
      }
      return UsirPage(
        title: title,
        // No device counts as verified when the server shows another identity
        // of the account, which this says.
        banner: const AccountBanner(),
        children: _sections(context, devices),
      );
    },
  );

  List<Widget> _sections(BuildContext context, List<AccountDevice> devices) {
    final texts = SecurityLocalizations.of(context);
    final others = devices.where((device) => !device.thisPhone).toList();
    return [
      if (_load.error case final error?) ErrorNotice(error: error),
      Section(
        title: texts.securityThisPhone,
        footer: others.isEmpty ? texts.securityDevicesNone : null,
        children: [
          for (final device in devices)
            if (device.thisPhone)
              SectionRow(
                leading: const Icon(Icons.smartphone_outlined),
                title: deviceName(context, device),
              ),
        ],
      ),
      if (others.isNotEmpty)
        Section(
          title: texts.securityOtherDevices,
          footer: texts.securityDevicesNote,
          children: [
            for (final device in others)
              SectionRow(
                key: Key('device.${device.deviceId}'),
                leading: device.verified
                    ? const Icon(Icons.smartphone_outlined)
                    : Icon(
                        Tone.warning.icon,
                        color: Tone.warning.ink(UsirColors.of(context)),
                      ),
                title: deviceName(context, device),
                subtitle: _about(context, device),
                onTap: () => _open(device),
              ),
          ],
        ),
    ];
  }

  static String _about(BuildContext context, AccountDevice device) {
    final texts = SecurityLocalizations.of(context);
    return [
      if (device.takingOver)
        texts.securityDeviceTakingOver
      else if (device.lastSeenAtMs == null)
        texts.securityDeviceNotSeen
      else
        texts.securityDeviceSeen(lastOnline(context, device)),
      if (!device.verified) texts.securityDeviceUnverified,
    ].join('\n');
  }
}
