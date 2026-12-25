// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../shell/all_sent.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/read_only_page.dart';
import '../common/common.dart';
import '../keys/l10n/keys_localizations.dart';
import '../keys/replace_key_page.dart';
import '../moving/l10n/moving_localizations.dart';
import '../moving/send_page.dart';
import 'l10n/security_localizations.dart';
import 'login_guard_value.dart';
import 'remove_device.dart';
import 'set_login_guard_page.dart';

/// Another phone that is logging in to the account right now, to which the
/// account goes once that is done: either the user is doing it, or somebody
/// got into the account and has to be stopped before that. Follows how it
/// goes on, up to the end. `NewPhoneStrip` opens it.
class NewPhonePage extends StatefulWidget {
  const NewPhonePage({super.key});

  @override
  State<NewPhonePage> createState() => _NewPhonePageState();
}

class _NewPhonePageState extends State<NewPhonePage> {
  final _remove = UserAction();

  /// The phone that the user has stopped. The server has logged it out, but
  /// this phone may hear of that only later.
  String? _stopped;

  @override
  void dispose() {
    _remove.dispose();
    super.dispose();
  }

  Future<void> _onRemove(NewPhone phone, {required bool isKeyIdentity}) async {
    final isRemoved = await removeDevice(
      context,
      deviceId: phone.deviceId,
      isKeyIdentity: isKeyIdentity,
      action: _remove,
    );
    if (isRemoved && mounted) setState(() => _stopped = phone.deviceId);
  }

  /// Every other device is out of the account once a new one counts.
  Future<void> _onSetGuard(NewPhone phone, {required bool has}) async {
    final isSet = await setLoginGuard(context, changes: has);
    if (isSet && mounted) setState(() => _stopped = phone.deviceId);
  }

  @override
  Widget build(BuildContext context) => LoginGuardValue(
    builder: (context, state) => CoreValue(
      stream: (core) => core.sessionState(),
      builder: (context, session) => switch ((session, state.login)) {
        // The other phone has made it.
        (SessionState(phase: SessionPhase.readOnly, isLoggedIn: false), _) =>
          const ReadOnlyPage(),
        (SessionState(:final newPhone?), final login?)
            when newPhone.deviceId != _stopped =>
          ListenableBuilder(
            listenable: _remove,
            builder: (context, _) =>
                _logsIn(context, newPhone, login, state.guard),
          ),
        (SessionState(isLoggedIn: true), final login?) => _isOver(
          context,
          login,
        ),
        // Or the account has left this phone, and the app closes the page.
        _ => UsirPage.custom(
          title: SecurityLocalizations.of(context).securityNewPhone,
          body: switch (state.error) {
            final error? => PageError(error: error, onRetry: state.reload),
            null => const PageLoading(),
          },
        ),
      },
    ),
  );

  Widget _logsIn(
    BuildContext context,
    NewPhone phone,
    LoginIdentity login,
    LoginGuard? guard,
  ) {
    final texts = SecurityLocalizations.of(context);
    final movingTexts = MovingLocalizations.of(context);
    final hasCodes =
        login is LoginIdentity_Email || login is LoginIdentity_Phone;
    // Until the server has said so, it has none: that only changes words.
    final hasGuard = guard?.enabled ?? false;
    final isBusy = _remove.running;
    return StepPage(
      heading: texts.securityNewPhone,
      intro: texts.securityNewPhoneText,
      actions: [
        if (hasCodes)
          UsirButton(
            key: const Key('newPhone.guard'),
            label: hasGuard
                ? texts.securityNewPhoneChangeGuard
                : texts.securityNewPhoneSetGuard,
            onPressed: isBusy ? null : () => _onSetGuard(phone, has: hasGuard),
          ),
        UsirButton(
          key: const Key('newPhone.remove'),
          label: hasCodes
              ? texts.securityNewPhoneOnlyRemove
              : texts.securityNewPhoneRemove,
          rank: hasCodes ? ButtonRank.plain : ButtonRank.primary,
          danger: true,
          busy: isBusy,
          onPressed: () =>
              _onRemove(phone, isKeyIdentity: login is LoginIdentity_Key),
        ),
      ],
      children: [
        Section(
          footer: texts.securityNewPhoneNameNote,
          children: [
            SectionRow(
              leading: const Icon(Icons.smartphone_outlined),
              title: nameLine(phone.name) ?? texts.securityDeviceNoName,
            ),
          ],
        ),
        if (AllSent.of(context))
          NoticeCard(
            title: movingTexts.movingAllSent,
            text: movingTexts.movingAllSentText(movingTexts.movingStart),
          )
        else
          NoticeCard(
            title: texts.securityNewPhoneYou,
            text: texts.securityNewPhoneYouText,
            actions: [
              UsirButton(
                key: const Key('newPhone.send'),
                label: movingTexts.movingSend,
                rank: ButtonRank.plain,
                expand: false,
                onPressed: isBusy
                    ? null
                    : () => openPage<void>(
                        context,
                        const SendPage(),
                        modal: true,
                      ),
              ),
            ],
          ),
        NoticeCard(
          tone: Tone.danger,
          title: texts.securityNewPhoneNotYou,
          text: texts.securityNewPhoneNotYouText(
            hasGuard ? '${_kindOf(login)}Guard' : _kindOf(login),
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

  /// The other phone does not log in any more: the user stopped it, or it
  /// gave up. Whoever that was can still try again.
  Widget _isOver(BuildContext context, LoginIdentity login) {
    final texts = SecurityLocalizations.of(context);
    final isKeyIdentity = login is LoginIdentity_Key;
    return StepPage(
      heading: texts.securityNewPhoneOver,
      intro: texts.securityNewPhoneOverText,
      actions: [
        if (isKeyIdentity)
          UsirButton(
            key: const Key('newPhone.replaceKey'),
            label: KeysLocalizations.of(context).keysReplace,
            onPressed: () => openPage<void>(context, const ReplaceKeyPage()),
          ),
        UsirButton(
          key: const Key('newPhone.done'),
          label: CommonLocalizations.of(context).commonDone,
          rank: isKeyIdentity ? ButtonRank.plain : ButtonRank.primary,
          onPressed: () => closePage(context),
        ),
      ],
      children: [
        NoticeCard(
          tone: Tone.warning,
          title: texts.securityNewPhoneAfter,
          text: texts.securityNewPhoneAfterText(_kindOf(login)),
        ),
      ],
    );
  }

  /// How the account logs in, for the texts.
  static String _kindOf(LoginIdentity login) => switch (login) {
    LoginIdentity_Email() => 'email',
    LoginIdentity_Phone() => 'phone',
    LoginIdentity_Google() => 'google',
    LoginIdentity_Apple() => 'apple',
    LoginIdentity_Key() => 'key',
  };
}
