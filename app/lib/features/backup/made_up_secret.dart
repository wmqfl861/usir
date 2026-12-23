// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/system_services.dart';
import '../common/common.dart';
import 'l10n/backup_localizations.dart';

/// A password or a key that the app has made up, for the user to keep: on
/// paper, or in a password manager with a tap. It goes nowhere on its own,
/// and belongs on a [SecretScreen].
class MadeUpSecret extends StatelessWidget {
  const MadeUpSecret({super.key, required this.secret});

  /// The secret. A long one has spaces in it, and the parts between them
  /// stand below each other, so that nobody loses their place.
  final String secret;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsetsDirectional.only(start: Gaps.l, end: Gaps.xs),
    child: Row(
      children: [
        Expanded(
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: Gaps.m),
            child: _parts(context),
          ),
        ),
        IconButton(
          key: const Key('madeUp.copy'),
          tooltip: MaterialLocalizations.of(context).copyButtonLabel,
          icon: Icon(Icons.copy, color: UsirColors.of(context).accent),
          onPressed: () => _copy(context),
        ),
      ],
    ),
  );

  Widget _parts(BuildContext context) {
    final style = Theme.of(context).textTheme.titleLarge!;
    // Read out letter by letter.
    Widget text(String part) =>
        Text.rich(TextSpan(text: part, spellOut: true), style: style);
    final parts = secret.split(' ');
    if (parts.length == 1) return text(secret);
    final width = _widest(context, parts, style);
    return MergeSemantics(
      child: Wrap(
        spacing: Gaps.l,
        runSpacing: Gaps.xs,
        children: [
          for (final part in parts) SizedBox(width: width, child: text(part)),
        ],
      ),
    );
  }

  /// How wide the widest of [parts] is.
  static double _widest(
    BuildContext context,
    List<String> parts,
    TextStyle style,
  ) {
    final painter = TextPainter(
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    );
    var width = 0.0;
    for (final part in parts) {
      painter
        ..text = TextSpan(text: part, style: style)
        ..layout();
      width = math.max(width, painter.width);
    }
    painter.dispose();
    return width.ceilToDouble();
  }

  Future<void> _copy(BuildContext context) async {
    await SystemScope.of(context).copySecret(secret);
    if (context.mounted) {
      toast(context, CommonLocalizations.of(context).commonCopied);
    }
  }
}

/// Asks for the end of a secret that the app has made up, to see that the
/// user has kept it before the page closes.
class TypeBackField extends StatelessWidget {
  const TypeBackField({
    super.key,
    required this.controller,
    required this.secret,
    this.enabled = true,
  });

  /// Holds what is typed.
  final TextEditingController controller;

  /// The secret.
  final String secret;

  /// Whether it can be changed now.
  final bool enabled;

  /// How many characters it asks for.
  static const count = 4;

  /// What the user has to type for [secret].
  static String endOf(String secret) => secret.substring(secret.length - count);

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) {
      final texts = BackupLocalizations.of(context);
      return LabeledField(
        label: texts.backupTypeBack(count),
        field: (label) => TextField(
          controller: controller,
          enabled: enabled,
          autocorrect: false,
          enableSuggestions: false,
          enableIMEPersonalizedLearning: false,
          decoration: InputDecoration(
            label: label,
            // Nothing is wrong while it can still become the right one.
            errorText: endOf(secret).startsWith(controller.text.trim())
                ? null
                : texts.backupNewPasswordDiffers,
          ),
        ),
      );
    },
  );
}
