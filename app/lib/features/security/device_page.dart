// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/reauth.dart';
import '../common/common.dart';
import 'l10n/security_localizations.dart';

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

/// Another phone that is logged in to the account, which can be removed.
/// Closes with true once it is.
class DevicePage extends StatefulWidget {
  const DevicePage({super.key, required this.device});

  /// The phone.
  final AccountDevice device;

  @override
  State<DevicePage> createState() => _DevicePageState();
}

class _DevicePageState extends State<DevicePage> {
  final _remove = UserAction();

  @override
  void dispose() {
    _remove.dispose();
    super.dispose();
  }

  Future<void> _onRemove(SecurityState state) async {
    final texts = SecurityLocalizations.of(context);
    final security = CoreScope.of(context).security();
    final about = texts.securityDeviceRemoveText(_kind(state));
    // Its key vouches for a key identity, so nothing else asks.
    if (state.keyIdentity) {
      final sure = await confirm(
        context,
        title: texts.securityDeviceRemove,
        text: about,
        confirmLabel: texts.securityDeviceRemoveGo,
        danger: true,
      );
      if (!sure || !mounted) return;
    }
    Reauth? reauth;
    final went = await _remove.run(
      () async => reauth = await security.removeDevice(
        deviceId: widget.device.deviceId,
      ),
    );
    if (!went || !mounted) return;
    if (reauth case final reauth?) {
      final isRemoved = await verifyAgain(
        context,
        reauth: reauth,
        texts: ReauthTexts(
          heading: texts.securityDeviceRemove,
          intro: about,
          action: texts.securityDeviceRemoveGo,
          describe: _describe,
        ),
      );
      if (!isRemoved || !mounted) return;
    }
    closePageOf(context, true);
  }

  /// Whose devices these are, for the texts.
  static String _kind(SecurityState state) =>
      state.keyIdentity ? 'key' : 'other';

  static String? _describe(BuildContext context, UsirError error) =>
      error.kind == ErrorKind.notFound
      ? SecurityLocalizations.of(context).securityDeviceGone
      : null;

  @override
  Widget build(BuildContext context) {
    final texts = SecurityLocalizations.of(context);
    final device = widget.device;
    return CoreValue(
      stream: (core) => core.security().securityState(),
      builder: (context, state) => ListenableBuilder(
        listenable: _remove,
        builder: (context, _) => StepPage(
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
                title: device.takingOver
                    ? texts.securityDeviceTakingOver
                    : null,
                text: texts.securityDeviceWarning(_kind(state)),
              ),
            if (_remove.error case final error?)
              ErrorNotice(error: error, text: _describe(context, error)),
          ],
        ),
      ),
    );
  }
}
