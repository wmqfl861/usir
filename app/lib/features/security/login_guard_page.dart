// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/code_reauth_page.dart';
import '../common/common.dart';
import 'l10n/security_localizations.dart';
import 'login_guard_value.dart';
import 'set_login_guard_page.dart';

/// The login passphrase of the account: whether it has one, and the ways to
/// set, change and remove it. For an account that logs in with codes.
class LoginGuardPage extends StatefulWidget {
  const LoginGuardPage({super.key});

  @override
  State<LoginGuardPage> createState() => _LoginGuardPageState();
}

class _LoginGuardPageState extends State<LoginGuardPage> {
  final _remove = UserAction();

  @override
  void dispose() {
    _remove.dispose();
    super.dispose();
  }

  Future<void> _onSet(LoginGuardState state, {required bool changes}) async {
    final texts = SecurityLocalizations.of(context);
    final isOwner = await confirmOwner(
      context,
      reason: changes
          ? texts.securityGuardChangeHeading
          : texts.securityGuardNewHeading,
    );
    if (!isOwner || !mounted) return;
    final isSet = await openPage<bool>(
      context,
      SetLoginGuardPage(changes: changes),
    );
    if (isSet != true || !mounted) return;
    toast(context, texts.securityGuardIsSet);
    await state.reload();
  }

  Future<void> _onRemove(LoginGuardState state) async {
    final texts = SecurityLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    final isOwner = await confirmOwner(
      context,
      reason: texts.securityGuardRemoveHeading,
    );
    if (!isOwner || !mounted) return;
    Reauth? reauth;
    final asked = await _remove.run(
      () async => reauth = await auth.removeLoginGuard(),
    );
    if (!asked || !mounted) return;
    // None when another device has removed it meanwhile.
    if (reauth case final reauth?) {
      final isRemoved = await openPage<bool>(
        context,
        CodeReauthPage(
          reauth: reauth,
          heading: texts.securityGuardRemoveHeading,
          intro: texts.securityGuardRemoveText,
          action: texts.securityGuardRemove,
        ),
      );
      if (isRemoved != true || !mounted) return;
    }
    toast(context, texts.securityGuardIsOff);
    await state.reload();
  }

  @override
  Widget build(BuildContext context) => LoginGuardValue(
    builder: (context, state) => switch ((state.guard, state.error)) {
      (final guard?, _) => _page(context, state, guard),
      (null, final error?) => _empty(
        PageError(error: error, onRetry: state.reload),
      ),
      (null, null) => _empty(const PageLoading()),
    },
  );

  Widget _empty(Widget body) => UsirPage.custom(
    title: SecurityLocalizations.of(context).securityGuard,
    body: body,
  );

  Widget _page(BuildContext context, LoginGuardState state, LoginGuard guard) {
    final texts = SecurityLocalizations.of(context);
    final setAt = guard.setAtMs;
    return ListenableBuilder(
      listenable: _remove,
      builder: (context, _) => StepPage(
        heading: texts.securityGuard,
        intro: texts.securityGuardIntro,
        actions: [
          UsirButton(
            key: const Key('guard.set'),
            label: guard.enabled
                ? texts.securityGuardChange
                : texts.securityGuardSet,
            onPressed: _remove.running
                ? null
                : () => _onSet(state, changes: guard.enabled),
          ),
          if (guard.enabled)
            UsirButton(
              key: const Key('guard.remove'),
              label: texts.securityGuardRemove,
              rank: ButtonRank.plain,
              busy: _remove.running,
              onPressed: () => _onRemove(state),
            ),
        ],
        children: [
          ?LoginGuardWarning.of(state),
          Section(
            footer: guard.enabled ? texts.securityGuardForgotten : null,
            children: [
              SectionRow(
                title: texts.securityGuardNew,
                value: guard.enabled
                    ? texts.securityIsSet
                    : texts.securityNotSet,
              ),
              if (setAt != null)
                SectionRow(
                  title: texts.securityGuardSetAt,
                  value: fullTime(
                    context,
                    DateTime.fromMillisecondsSinceEpoch(setAt),
                  ),
                ),
            ],
          ),
          if (_remove.error case final error?) ErrorNotice(error: error),
        ],
      ),
    );
  }
}
