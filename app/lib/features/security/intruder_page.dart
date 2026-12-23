// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../account/login_texts.dart';
import '../common/common.dart';
import '../keys/l10n/keys_localizations.dart';
import '../keys/replace_key_page.dart';
import '../recovery/l10n/recovery_localizations.dart';
import '../recovery/reset_identity_page.dart';
import 'devices_page.dart';
import 'l10n/security_localizations.dart';
import 'login_guard_page.dart';
import 'login_guard_value.dart';

/// What the user does, one thing after the other, once somebody has got
/// into the account and put other encryption keys there: log out their
/// phone, keep them from logging in again, and only then make new keys,
/// which they could otherwise replace once more.
class IntruderPage extends StatelessWidget {
  const IntruderPage({super.key});

  @override
  Widget build(BuildContext context) => LoginGuardValue(
    builder: (context, state) => switch (state.login) {
      null => UsirPage.custom(
        title: SecurityLocalizations.of(context).securityIntruder,
        body: switch (state.error) {
          final error? => PageError(error: error, onRetry: state.reload),
          null => const PageLoading(),
        },
      ),
      final login => _page(context, state, loginOf(login).$1),
    },
  );

  static Widget _page(
    BuildContext context,
    LoginGuardState state,
    LoginMethod method,
  ) {
    final texts = SecurityLocalizations.of(context);
    final isKeyIdentity = method == LoginMethod.key;
    final hasCodes = method == LoginMethod.email || method == LoginMethod.phone;
    final hasGuard = state.guard?.enabled ?? false;
    return StepPage(
      heading: texts.securityIntruder,
      intro: texts.securityIntruderText,
      children: [
        Section(
          children: [
            SectionRow(
              key: const Key('intruder.devices'),
              leading: const _Number(1),
              title: texts.securityIntruderDevices,
              subtitle: texts.securityIntruderDevicesText,
              onTap: () => openPage<void>(context, const DevicesPage()),
            ),
            // Its key is how a key identity logs in.
            if (!isKeyIdentity)
              SectionRow(
                key: const Key('intruder.login'),
                leading: const _Number(2),
                title: texts.securityIntruderLogin(
                  hasCodes && hasGuard ? 'guard' : method.name,
                ),
                subtitle: texts.securityIntruderLoginText(method.name),
                // The app cannot change the password of a Google or Apple
                // account.
                onTap: hasCodes ? () => _openGuard(context, state) : null,
              ),
            if (isKeyIdentity)
              SectionRow(
                key: const Key('intruder.replaceKey'),
                leading: const _Number(2),
                title: KeysLocalizations.of(context).keysReplace,
                subtitle: texts.securityIntruderKeyText,
                onTap: () => openPage<void>(context, const ReplaceKeyPage()),
              )
            else
              SectionRow(
                key: const Key('intruder.reset'),
                leading: const _Number(3),
                title: RecoveryLocalizations.of(context).recoveryReset,
                subtitle: texts.securityIntruderResetText,
                onTap: () => openPage<void>(context, const ResetIdentityPage()),
              ),
          ],
        ),
      ],
    );
  }

  static Future<void> _openGuard(
    BuildContext context,
    LoginGuardState state,
  ) async {
    await openPage<void>(context, const LoginGuardPage());
    await state.reload();
  }
}

/// Which of the steps a row is.
class _Number extends StatelessWidget {
  const _Number(this.number);

  final int number;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: IconTheme.of(context).size,
    child: Text(
      '$number',
      textAlign: TextAlign.center,
      style: Theme.of(context).textTheme.titleMedium,
    ),
  );
}
