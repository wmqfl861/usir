// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import 'l10n/keys_localizations.dart';

/// A field for the 12 words of a key identity. While the user types it says
/// how many there are and what cannot be right, and offers the words that
/// the letters of the last one can become; the keyboard neither suggests
/// nor learns anything.
class MnemonicField extends StatelessWidget {
  const MnemonicField({
    super.key,
    required this.controller,
    this.enabled = true,
    this.onChanged,
  });

  /// Holds what is typed, for `AuthApi.checkMnemonic`.
  final TextEditingController controller;

  /// Whether it can be changed now.
  final bool enabled;

  /// Called on every change.
  final VoidCallback? onChanged;

  /// How many words a key has.
  static const wordCount = 12;

  static final _space = RegExp(r'\s');
  static final _ascii = RegExp(r'^[\x00-\x7f]*$');

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    return ListenableBuilder(
      listenable: controller,
      builder: (context, _) {
        final value = controller.value;
        // What an input method still turns into characters is no word yet,
        // such as the pinyin of a Chinese one.
        final composes =
            value.isComposingRangeValid && !value.composing.isCollapsed;
        final settled = composes
            ? value.composing.textBefore(value.text)
            : value.text;
        final check = auth.checkMnemonic(text: settled);
        final beginning = _beginning(value, settled);
        final completions = [
          if (enabled && beginning.isNotEmpty)
            for (final word in auth.completeMnemonicWord(prefix: beginning))
              if (word != beginning) word,
        ];
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Gaps.xs,
          children: [
            LabeledField(
              label: texts.keysWordsLabel,
              field: (label) => TextField(
                controller: controller,
                enabled: enabled,
                autofocus: true,
                autocorrect: false,
                enableSuggestions: false,
                enableIMEPersonalizedLearning: false,
                textInputAction: TextInputAction.done,
                keyboardType: TextInputType.text,
                minLines: 3,
                maxLines: null,
                decoration: _decoration(
                  texts,
                  label,
                  check,
                  stillTyping: completions.isNotEmpty,
                ),
                onChanged: (_) => onChanged?.call(),
              ),
            ),
            if (completions.isNotEmpty)
              Wrap(
                spacing: Gaps.s,
                children: [
                  for (final word in completions)
                    ActionChip(
                      key: Key('keys.complete.$word'),
                      label: Text(word),
                      onPressed: () => _complete(beginning, word),
                    ),
                ],
              ),
          ],
        );
      },
    );
  }

  /// The letters of the word that the user is typing at the end; empty when
  /// they are doing something else.
  static String _beginning(TextEditingValue value, String settled) {
    final text = value.text;
    final isAtEnd =
        value.selection.isCollapsed && value.selection.end == text.length;
    if (!isAtEnd || !_ascii.hasMatch(settled)) return '';
    final typed = text.substring(text.lastIndexOf(_space) + 1).toLowerCase();
    return _ascii.hasMatch(typed) ? typed : '';
  }

  void _complete(String beginning, String word) {
    final text = controller.text;
    final completed =
        '${text.substring(0, text.length - beginning.length)}$word ';
    controller.value = TextEditingValue(
      text: completed,
      selection: TextSelection.collapsed(offset: completed.length),
    );
    onChanged?.call();
  }

  InputDecoration _decoration(
    KeysLocalizations texts,
    Widget label,
    MnemonicCheck check, {
    required bool stillTyping,
  }) {
    final words = check.words;
    final judged = stillTyping && words.isNotEmpty
        ? words.take(words.length - 1)
        : words;
    final unknown = judged.where((word) => !word.known).firstOrNull;
    final String? error;
    if (unknown != null) {
      error = texts.keysWordUnknown(unknown.text);
    } else if (words.length > wordCount) {
      error = texts.keysWordsTooMany(words.length);
    } else if (check.problem == MnemonicProblem.checksum) {
      error = texts.keysWordsChecksum;
    } else {
      error = null;
    }
    return InputDecoration(
      label: label,
      helperText: texts.keysWordsCount(words.length),
      errorText: error,
    );
  }
}
