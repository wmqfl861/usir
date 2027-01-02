// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';
import 'profile_page.dart';

/// Lets the user change the name of the account, or take it away.
class NamePage extends StatefulWidget {
  const NamePage({super.key, required this.current});

  /// The name that the account has now.
  final String? current;

  /// The longest name that the core library takes, in characters without
  /// the white space around it (`SettingsApi.setName`).
  static const maxLength = 64;

  @override
  State<NamePage> createState() => _NamePageState();
}

class _NamePageState extends State<NamePage> {
  late final _name = TextEditingController(text: widget.current);
  final _save = UserAction();

  @override
  void dispose() {
    _name.dispose();
    _save.dispose();
    super.dispose();
  }

  String get _wanted => _name.text.trim();

  bool get _isTooLong => _wanted.runes.length > NamePage.maxLength;

  Future<void> _onSave() async {
    if (_isTooLong) return;
    final name = _wanted;
    final saved = await _save.run(
      () =>
          CoreScope.of(context)
              .settings()
              .setName(name: name.isEmpty ? null : name),
    );
    if (saved && mounted) closePageOf(context);
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return NameNote(
      builder: (context, note) => ListenableBuilder(
        listenable: Listenable.merge([_name, _save]),
        builder: (context, _) => StepPage(
          heading: texts.meNameHeading,
          intro: note,
          actions: [
            UsirButton(
              key: const Key('name.save'),
              label: texts.meSave,
              busy: _save.running,
              onPressed: _isTooLong || _wanted == (widget.current ?? '')
                  ? null
                  : _onSave,
            ),
          ],
          children: [
            LabeledField(
              label: texts.meName,
              field: (label) => TextField(
                key: const Key('name.field'),
                controller: _name,
                autofocus: true,
                enabled: !_save.running,
                textInputAction: TextInputAction.done,
                decoration: InputDecoration(
                  label: label,
                  helperText: texts.meNameHelper,
                  errorText: _isTooLong ? texts.meNameTooLong : null,
                ),
                onChanged: (_) => _save.clear(),
                onSubmitted: (_) => _onSave(),
              ),
            ),
            if (_save.error case final error?) ErrorNotice(error: error),
          ],
        ),
      ),
    );
  }
}
