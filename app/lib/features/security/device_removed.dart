// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../account/login_texts.dart';
import '../common/common.dart';
import '../keys/l10n/keys_localizations.dart';
import '../keys/replace_key_page.dart';
import '../recovery/l10n/recovery_localizations.dart';
import '../recovery/reset_identity_page.dart';
import 'l10n/security_localizations.dart';
import 'login_guard_value.dart';
import 'set_login_guard_page.dart';

/// What the user does about [device] once it is out of the account, unless
/// it is with them: what was on it is still there, and whoever logged in on
/// it can do so again. A step of the page that has removed it.
class DeviceRemoved extends StatelessWidget {
  const DeviceRemoved({
    super.key,
    required this.device,
    required this.isKeyIdentity,
  });

  /// The phone.
  final AccountDevice device;

  /// Whether the account is one, so that the phone had its key.
  final bool isKeyIdentity;

  @override
  Widget build(BuildContext context) {
    // The encryption keys of a regular account never get to a phone that
    // nobody has verified: what counts there is how it could log in.
    if (!isKeyIdentity && !device.verified) {
      return LoginGuardValue(builder: _cameIn);
    }
    final texts = SecurityLocalizations.of(context);
    return _page(
      context,
      intro: texts.securityRemovedText,
      title: device.verified
          ? texts.securityRemovedLost
          : texts.securityRemovedStranger,
      text: device.verified
          ? texts.securityRemovedLostText(isKeyIdentity ? 'key' : 'other')
          : texts.securityRemovedStrangerText,
      action: isKeyIdentity
          ? KeysLocalizations.of(context).keysReplace
          : RecoveryLocalizations.of(context).recoveryReset,
      onAction: () => replacePage<void>(
        context,
        isKeyIdentity ? const ReplaceKeyPage() : const ResetIdentityPage(),
      ),
    );
  }

  Widget _cameIn(BuildContext context, LoginGuardState state) {
    final texts = SecurityLocalizations.of(context);
    final login = state.login;
    final hasCodes =
        login is LoginIdentity_Email || login is LoginIdentity_Phone;
    // Until the server has said so, it has none: that only changes words.
    final has = state.guard?.enabled ?? false;
    return _page(
      context,
      title: texts.securityRemovedStranger,
      text: switch (login) {
        null => null,
        final login => texts.securityNewPhoneAfterText(loginOf(login).$1.name),
      },
      action: switch (has) {
        _ when !hasCodes => null,
        true => texts.securityGuardChangeHeading,
        false => texts.securityGuardNewHeading,
      },
      onAction: () => _onSetGuard(context, has: has),
    );
  }

  static Future<void> _onSetGuard(
    BuildContext context, {
    required bool has,
  }) async {
    final isSet = await setLoginGuard(context, changes: has);
    if (!isSet || !context.mounted) return;
    toast(context, SecurityLocalizations.of(context).securityGuardIsSet);
    closePageOf<void>(context);
  }

  /// [text] says what to do and [action] does it, where the app can.
  Widget _page(
    BuildContext context, {
    String? intro,
    required String title,
    required String? text,
    required String? action,
    required VoidCallback onAction,
  }) {
    final texts = SecurityLocalizations.of(context);
    return StepPage(
      heading: texts.securityDeviceRemoved,
      intro: intro,
      actions: [
        if (action != null)
          UsirButton(
            key: const Key('removed.go'),
            label: action,
            onPressed: onAction,
          ),
        UsirButton(
          key: const Key('removed.fine'),
          label: action == null
              ? CommonLocalizations.of(context).commonDone
              : texts.securityRemovedFine,
          rank: action == null ? ButtonRank.primary : ButtonRank.secondary,
          onPressed: () => closePage(context),
        ),
      ],
      children: [
        if (text != null)
          NoticeCard(tone: Tone.warning, title: title, text: text),
      ],
    );
  }
}
