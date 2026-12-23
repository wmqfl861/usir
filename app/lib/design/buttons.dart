// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'tokens.dart';
import 'whole_text.dart';

/// How much a [UsirButton] stands out.
enum ButtonRank {
  /// The one thing a page is for.
  primary,

  /// Another way to go on.
  secondary,

  /// Something beside the point.
  plain,
}

/// A button as wide as its page. While [busy] it shows that its action is
/// running and takes no taps.
class UsirButton extends StatelessWidget {
  const UsirButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.rank = ButtonRank.primary,
    this.icon,
    this.busy = false,
    this.danger = false,
    this.expand = true,
  });

  /// What it does.
  final String label;

  /// Does it; without it the button is off.
  final VoidCallback? onPressed;

  /// How much it stands out.
  final ButtonRank rank;

  /// An icon before the label.
  final IconData? icon;

  /// Whether the action is running.
  final bool busy;

  /// Whether the action cannot be undone.
  final bool danger;

  /// Whether the button fills the width.
  final bool expand;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final ink = danger ? colors.danger : colors.accent;
    final onInk = danger ? colors.onDanger : colors.onAccent;
    final onPressed = busy ? null : this.onPressed;
    final child = _Label(label: label, icon: icon, busy: busy);
    final button = switch (rank) {
      ButtonRank.primary => FilledButton(
        onPressed: onPressed,
        style: FilledButton.styleFrom(
          backgroundColor: ink,
          foregroundColor: onInk,
          disabledBackgroundColor: busy ? ink : null,
          disabledForegroundColor: busy ? onInk : null,
        ),
        child: child,
      ),
      ButtonRank.secondary => OutlinedButton(
        onPressed: onPressed,
        style: OutlinedButton.styleFrom(
          foregroundColor: ink,
          backgroundColor: colors.surface,
          disabledForegroundColor: busy ? ink : null,
        ),
        child: child,
      ),
      ButtonRank.plain => TextButton(
        onPressed: onPressed,
        style: TextButton.styleFrom(
          foregroundColor: ink,
          disabledForegroundColor: busy ? ink : null,
        ),
        child: child,
      ),
    };
    return expand ? SizedBox(width: double.infinity, child: button) : button;
  }
}

class _Label extends StatelessWidget {
  const _Label({required this.label, required this.icon, required this.busy});

  final String label;
  final IconData? icon;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    // Where labels start in line with a text above, all their lines do.
    final alignment = TextButtonTheme.of(context).style?.alignment;
    final text = WholeText(
      label,
      textAlign: alignment == AlignmentDirectional.centerStart
          ? TextAlign.start
          : TextAlign.center,
    );
    final content = icon == null
        ? text
        : Row(
            mainAxisSize: MainAxisSize.min,
            spacing: Gaps.s,
            children: [
              Icon(icon),
              Flexible(child: text),
            ],
          );
    if (!busy) return content;
    return Stack(
      alignment: Alignment.center,
      children: [
        // Keeps the size of the button and its name for screen readers.
        Opacity(opacity: 0, alwaysIncludeSemantics: true, child: content),
        SizedBox.square(
          dimension: 20,
          child: CircularProgressIndicator(
            strokeWidth: 2.5,
            color: DefaultTextStyle.of(context).style.color,
          ),
        ),
      ],
    );
  }
}
