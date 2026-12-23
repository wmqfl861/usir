// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'l10n/common_localizations.dart';

/// A field for a password, passphrase or key: hidden until the user asks to
/// see it, and kept out of the keyboard's suggestions and its dictionary.
class SecretField extends StatefulWidget {
  const SecretField({
    super.key,
    required this.controller,
    required this.label,
    this.helper,
    this.error,
    this.enabled = true,
    this.autofocus = false,
    this.autofillHints,
    this.textInputAction,
    this.onChanged,
    this.onSubmitted,
  });

  /// Holds what is typed.
  final TextEditingController controller;

  /// What to type.
  final String label;

  /// What it must be like.
  final String? helper;

  /// What is wrong with it.
  final String? error;

  /// Whether it can be changed now.
  final bool enabled;

  /// Whether the keyboard comes up for it at once.
  final bool autofocus;

  /// What password managers may fill in; nothing by default.
  final Iterable<String>? autofillHints;

  /// The key at the corner of the keyboard.
  final TextInputAction? textInputAction;

  /// Takes every change.
  final ValueChanged<String>? onChanged;

  /// Takes the text when the user is done.
  final ValueChanged<String>? onSubmitted;

  @override
  State<SecretField> createState() => _SecretFieldState();
}

class _SecretFieldState extends State<SecretField> {
  bool _shown = false;

  @override
  Widget build(BuildContext context) {
    final texts = CommonLocalizations.of(context);
    return LabeledField(
      label: widget.label,
      hasIcon: true,
      field: (label) => TextField(
        controller: widget.controller,
        enabled: widget.enabled,
        autofocus: widget.autofocus,
        obscureText: !_shown,
        autocorrect: false,
        enableSuggestions: false,
        enableIMEPersonalizedLearning: false,
        keyboardType: TextInputType.visiblePassword,
        autofillHints: widget.autofillHints,
        textInputAction: widget.textInputAction,
        onChanged: widget.onChanged,
        onSubmitted: widget.onSubmitted,
        decoration: InputDecoration(
          label: label,
          helperText: widget.helper,
          errorText: widget.error,
          suffixIcon: IconButton(
            tooltip: _shown ? texts.commonHideSecret : texts.commonShowSecret,
            icon: Icon(
              _shown
                  ? Icons.visibility_off_outlined
                  : Icons.visibility_outlined,
            ),
            onPressed: () => setState(() => _shown = !_shown),
          ),
        ),
      ),
    );
  }
}

/// A field for the digits of a code that came by email or SMS. The phone
/// can fill it in from the message, and [onCompleted] gets the code once it
/// has all its digits.
class CodeField extends StatelessWidget {
  const CodeField({
    super.key,
    required this.controller,
    required this.label,
    this.length = 6,
    this.isFromMessage = true,
    this.error,
    this.enabled = true,
    this.onCompleted,
  });

  /// Holds what is typed.
  final TextEditingController controller;

  /// What to type.
  final String label;

  /// How many digits the code has.
  final int length;

  /// Whether the code comes in a message, from which the phone can fill it
  /// in.
  final bool isFromMessage;

  /// What is wrong with it.
  final String? error;

  /// Whether it can be changed now.
  final bool enabled;

  /// Takes the code once it has [length] digits.
  final ValueChanged<String>? onCompleted;

  @override
  Widget build(BuildContext context) {
    return LabeledField(
      label: label,
      field: (label) => TextField(
        controller: controller,
        enabled: enabled,
        autofocus: true,
        autofillHints: isFromMessage ? const [AutofillHints.oneTimeCode] : null,
        keyboardType: TextInputType.number,
        inputFormatters: [
          FilteringTextInputFormatter.digitsOnly,
          LengthLimitingTextInputFormatter(length),
        ],
        style: Theme.of(context).textTheme.headlineSmall!
            // Large digits need the room themselves.
            .copyWith(letterSpacing: TextSizes.areLarge(context) ? 1 : 8),
        decoration: InputDecoration(label: label, errorText: error),
        onChanged: (code) {
          if (code.length == length) onCompleted?.call(code);
        },
      ),
    );
  }
}
