// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'l10n/backup_localizations.dart';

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

  /// How much of it that is.
  static const askedBack = 4;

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

  /// Whether [again] cannot become what it has to be any more.
  bool get differs => !_expected.startsWith(again.text.trim());

  String get _expected => switch (_generated) {
    null => typed.text.trim(),
    final password => password.substring(password.length - askedBack),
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
    this.enabled = true,
  });

  /// The password.
  final NewPassword password;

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
          helper: check == NewPasswordCheck.fine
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
          children: [_MadeUp(password: generated)],
        ),
        if (password.asksBack)
          TextField(
            key: const Key('newPassword.again'),
            controller: password.again,
            enabled: enabled,
            autocorrect: false,
            enableSuggestions: false,
            enableIMEPersonalizedLearning: false,
            decoration: InputDecoration(
              labelText: texts.backupTypeBack(NewPassword.askedBack),
              errorText: password.differs
                  ? texts.backupNewPasswordDiffers
                  : null,
            ),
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

/// The password that the app has made up, which a tap copies: into a
/// password manager for example. It goes nowhere on its own.
class _MadeUp extends StatelessWidget {
  const _MadeUp({required this.password});

  final String password;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsetsDirectional.only(start: Gaps.l, end: Gaps.xs),
    child: Row(
      children: [
        Expanded(
          child: Text.rich(
            // Read out letter by letter.
            TextSpan(text: password, spellOut: true),
            key: const Key('newPassword.madeUp'),
            style: Theme.of(context).textTheme.titleLarge,
          ),
        ),
        IconButton(
          key: const Key('newPassword.copy'),
          tooltip: MaterialLocalizations.of(context).copyButtonLabel,
          icon: Icon(Icons.copy, color: UsirColors.of(context).accent),
          onPressed: () => copyText(context, password),
        ),
      ],
    ),
  );
}
