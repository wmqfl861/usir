// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'device_removed.dart';
import 'l10n/security_localizations.dart';
import 'remove_device.dart';

/// The name of [device], which whoever logged in on it chose.
String deviceName(BuildContext context, AccountDevice device) =>
    nameLine(device.name) ??
    SecurityLocalizations.of(context).securityDeviceNoName;

/// When the server last heard from [device].
String lastOnline(BuildContext context, AccountDevice device) =>
    switch (device.lastSeenAtMs) {
      final at? => fullTime(context, DateTime.fromMillisecondsSinceEpoch(at)),
      null => SecurityLocalizations.of(context).securityDeviceNeverSeen,
    };

/// Another phone that is logged in to the account, which can be removed; the
/// page goes on to what is left to do then.
class DevicePage extends StatefulWidget {
  const DevicePage({super.key, required this.device, required this.onRemoved});

  /// The phone.
  final AccountDevice device;

  /// Called once it is out of the account.
  final VoidCallback onRemoved;

  @override
  State<DevicePage> createState() => _DevicePageState();
}

class _DevicePageState extends State<DevicePage> {
  final _remove = UserAction();
  bool _isRemoved = false;

  @override
  void dispose() {
    _remove.dispose();
    super.dispose();
  }

  Future<void> _onRemove(SecurityState state) async {
    final isRemoved = await removeDevice(
      context,
      deviceId: widget.device.deviceId,
      isKeyIdentity: state.keyIdentity,
      action: _remove,
    );
    if (!isRemoved) return;
    widget.onRemoved();
    if (mounted) setState(() => _isRemoved = true);
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.security().securityState(),
    builder: (context, state) => ListenableBuilder(
      listenable: _remove,
      builder: (context, _) => _isRemoved && state != null
          ? DeviceRemoved(
              device: widget.device,
              isKeyIdentity: state.keyIdentity,
            )
          : _page(context, state),
    ),
  );

  Widget _page(BuildContext context, SecurityState? state) {
    final texts = SecurityLocalizations.of(context);
    final device = widget.device;
    return StepPage(
      heading: deviceName(context, device),
      actions: [
        UsirButton(
          key: const Key('device.remove'),
          label: texts.securityDeviceRemove,
          danger: true,
          busy: _remove.running,
          onPressed: state == null ? null : () => _onRemove(state),
        ),
      ],
      children: [
        Section(
          children: [
            SectionRow(
              title: texts.securityDeviceSeenTitle,
              value: lastOnline(context, device),
            ),
            SectionRow(
              title: texts.securityDeviceVerification,
              value: device.verified
                  ? texts.securityDeviceVerified
                  : texts.securityDeviceUnverified,
            ),
          ],
        ),
        if (state != null && !device.verified)
          NoticeCard(
            tone: Tone.warning,
            title: device.takingOver ? texts.securityDeviceTakingOver : null,
            text: texts.securityDeviceWarning(
              state.keyIdentity ? 'key' : 'other',
            ),
          ),
        if (_remove.error case final error?)
          ErrorNotice(
            error: error,
            text: removeDeviceErrorText(context, error),
          ),
      ],
    );
  }
}
