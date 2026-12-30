// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'l10n/backup_localizations.dart';
import 'made_up_secret.dart';

/// A new password for a file, or for getting the account's keys back: one
/// that the user makes up and types twice, or one that the app makes up. A
/// page creates one in its state, shows it with [NewPasswordFields] on a
/// `SecretScreen`, and disposes of it there.
class NewPassword extends ChangeNotifier {
  NewPassword(this._security, {this.asksBack = true}) {
    typed.addListener(notifyListeners);
    again.addListener(notifyListeners);
  }

  final SecurityApi _security;

  /// Whether the user types the end of a password that the app has made up,
  /// so that it is not lost with the page. Not needed where they type all
  /// of it later on.
  final bool asksBack;

  /// What the user types as the password.
  final typed = TextEditingController();

  /// What they type to show that they have it: all of [typed] once more, or
  /// the end of [generated].
  final again = TextEditingController();

  /// The password that the app has made up, if the user wants one.
  String? get generated => _generated;
  String? _generated;

  /// Makes up a password in place of the one the user would type, or
  /// another one.
  void generate() {
    typed.clear();
    again.clear();
    _generated = _security.generatePassword();
    notifyListeners();
  }

  /// Lets the user make one up after all.
  void typeOwn() {
    again.clear();
    _generated = null;
    notifyListeners();
  }

  /// Whether [typed] will do.
  NewPasswordCheck get check =>
      _security.checkNewPassword(password: typed.text);

  /// Whether the account cannot have what [typed] says now, however good it
  /// is: the core library has refused it ([refuse]). Spaces around it make no
  /// other password of it.
  bool get isRefused => typed.text.trim() == _refused;
  String? _refused;

  /// Notes that the core library has refused the password of now.
  void refuse() {
    _refused = typed.text.trim();
    notifyListeners();
  }

  /// Whether [again] cannot become what it has to be any more.
  bool get differs => !_expected.startsWith(again.text.trim());

  String get _expected => switch (_generated) {
    null => typed.text.trim(),
    final password => TypeBackField.endOf(password),
  };

  /// The password, once it will do and the user has shown that they have
  /// it; `null` before.
  String? get value {
    if (again.text.trim() != _expected && (_generated == null || asksBack)) {
      return null;
    }
    if (_generated case final password?) return password;
    return check == NewPasswordCheck.fine ? typed.text : null;
  }

  @override
  void dispose() {
    typed.dispose();
    again.dispose();
    super.dispose();
  }
}

/// The fields for a [NewPassword].
class NewPasswordFields extends StatelessWidget {
  const NewPasswordFields({
    super.key,
    required this.password,
    this.offersOne = true,
    this.enabled = true,
  });

  /// The password.
  final NewPassword password;

  /// Whether the user can have the app make one up.
  final bool offersOne;

  /// Whether it can be changed now.
  final bool enabled;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: password,
    builder: (context, _) => switch (password.generated) {
      null => _typed(context),
      final generated => _madeUp(context, generated),
    },
  );

  Widget _typed(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    final check = password.check;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Gaps.l,
      children: [
        SecretField(
          key: const Key('newPassword.typed'),
          controller: password.typed,
          label: texts.backupNewPassword,
          helper: check == NewPasswordCheck.fine && !password.isRefused
              ? texts.backupNewPasswordFine
              : texts.backupNewPasswordHint,
          error: check == NewPasswordCheck.tooSimple
              ? texts.backupNewPasswordSimple
              : null,
          enabled: enabled,
          textInputAction: TextInputAction.next,
        ),
        SecretField(
          key: const Key('newPassword.again'),
          controller: password.again,
          label: texts.backupNewPasswordAgain,
          error: password.differs ? texts.backupNewPasswordDiffers : null,
          enabled: enabled,
        ),
        if (offersOne)
          UsirButton(
            key: const Key('newPassword.generate'),
            label: texts.backupGenerate,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: enabled ? password.generate : null,
          ),
      ],
    );
  }

  Widget _madeUp(BuildContext context, String generated) {
    final texts = BackupLocalizations.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Gaps.l,
      children: [
        Section(
          title: texts.backupGeneratedTitle,
          footer: texts.backupGeneratedHint,
          children: [
            MadeUpSecret(
              key: const Key('newPassword.madeUp'),
              secret: generated,
            ),
          ],
        ),
        if (password.asksBack)
          TypeBackField(
            key: const Key('newPassword.again'),
            controller: password.again,
            secret: generated,
            enabled: enabled,
          ),
        Wrap(
          spacing: Gaps.l,
          children: [
            UsirButton(
              key: const Key('newPassword.another'),
              label: texts.backupGenerateAnother,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: enabled ? password.generate : null,
            ),
            UsirButton(
              key: const Key('newPassword.own'),
              label: texts.backupOwnPassword,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: enabled ? password.typeOwn : null,
            ),
          ],
        ),
      ],
    );
  }
}
