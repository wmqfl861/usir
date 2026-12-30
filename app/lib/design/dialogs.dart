// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'buttons.dart';
import 'text_size.dart';
import 'tokens.dart';
import 'whole_text.dart';

/// Asks the user to confirm something; true when they did.
///
/// [text] says what happens, and [details] go below it. For something that
/// cannot be undone set [danger], and say in [text] what is lost.
Future<bool> confirm(
  BuildContext context, {
  required String title,
  String? text,
  Widget? details,
  required String confirmLabel,
  String? cancelLabel,
  bool danger = false,
}) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => _Dialog(
      title: title,
      content: switch ((text, details)) {
        (null, null) => null,
        (final text?, null) => Text(text),
        (null, final details?) => details,
        (final text?, final details?) => Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Gaps.l,
          children: [Text(text), details],
        ),
      },
      actions: [
        UsirButton(
          label:
              cancelLabel ??
              MaterialLocalizations.of(context).cancelButtonLabel,
          rank: ButtonRank.plain,
          expand: false,
          onPressed: () => Navigator.of(context).pop(false),
        ),
        UsirButton(
          key: const Key('dialog.confirm'),
          label: confirmLabel,
          danger: danger,
          expand: false,
          onPressed: () => Navigator.of(context).pop(true),
        ),
      ],
    ),
  );
  return confirmed ?? false;
}

/// Tells the user something they have to acknowledge.
Future<void> tell(
  BuildContext context, {
  required String title,
  String? text,
  String? okLabel,
}) => showDialog<void>(
  context: context,
  builder: (context) => _Dialog(
    title: title,
    content: text == null ? null : Text(text),
    actions: [
      UsirButton(
        key: const Key('dialog.ok'),
        label: okLabel ?? MaterialLocalizations.of(context).okButtonLabel,
        expand: false,
        onPressed: () => Navigator.of(context).pop(),
      ),
    ],
  ),
);

/// A [title] with the [content] below it, which scroll together where they
/// are long, and the buttons.
class _Dialog extends StatelessWidget {
  const _Dialog({
    required this.title,
    required this.content,
    required this.actions,
  });

  final String title;
  final Widget? content;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) => Padding(
    // It keeps up with a keyboard that comes or goes. By itself an
    // [AlertDialog] is a little behind, and does not fit in the meantime.
    padding: MediaQuery.viewInsetsOf(context),
    child: MediaQuery.removeViewInsets(
      context: context,
      removeLeft: true,
      removeTop: true,
      removeRight: true,
      removeBottom: true,
      child: LayoutBuilder(
        builder: (context, constraints) => _dialog(
          context,
          // The buttons stay in sight, unless only a few lines fit: they would
          // leave no room for what they are about.
          isLow:
              constraints.maxHeight <
              10 * MediaQuery.textScalerOf(context).scale(16),
        ),
      ),
    ),
  );

  Widget _dialog(BuildContext context, {required bool isLow}) => AlertDialog(
    // Little is left of the page around it when large text needs the space,
    // and as much as Material leaves otherwise.
    insetPadding: TextSizes.areLarge(context)
        ? const EdgeInsets.all(Gaps.l)
        : null,
    title: WholeText(title),
    content: isLow
        ? Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Gaps.l,
            children: [
              ?content,
              OverflowBar(
                alignment: MainAxisAlignment.end,
                spacing: Gaps.s,
                overflowAlignment: OverflowBarAlignment.end,
                overflowSpacing: Gaps.xs,
                children: actions,
              ),
            ],
          )
        : content,
    scrollable: true,
    actionsOverflowButtonSpacing: Gaps.xs,
    actions: isLow ? null : actions,
  );
}

/// One entry of [choose].
class Choice<T> {
  const Choice({
    required this.value,
    required this.label,
    this.text,
    this.icon,
    this.danger = false,
  });

  /// What [choose] gives when the user takes this one.
  final T value;

  /// Its name.
  final String label;

  /// What it does.
  final String? text;

  /// A picture of it.
  final IconData? icon;

  /// Whether it cannot be undone.
  final bool danger;
}

/// Lets the user pick one of [choices] from the bottom of the screen; null
/// when they pick none.
Future<T?> choose<T>(
  BuildContext context, {
  String? title,
  required List<Choice<T>> choices,
}) => showModalBottomSheet<T>(
  context: context,
  // Without it a sheet may cover at most half of the screen.
  isScrollControlled: true,
  useSafeArea: true,
  builder: (context) {
    final colors = UsirColors.of(context);
    final texts = Theme.of(context).textTheme;
    return SafeArea(
      top: false,
      child: SingleChildScrollView(
        padding: const EdgeInsets.only(bottom: Gaps.s),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (title case final title?)
              Padding(
                padding: const EdgeInsets.fromLTRB(Gaps.xl, 0, Gaps.xl, Gaps.s),
                child: Semantics(
                  header: true,
                  child: Text(
                    title,
                    textAlign: TextAlign.center,
                    style: texts.bodyMedium!.copyWith(color: colors.muted),
                  ),
                ),
              ),
            for (final choice in choices)
              ListTile(
                contentPadding: const EdgeInsets.symmetric(horizontal: Gaps.xl),
                leading: choice.icon == null
                    ? null
                    : Icon(
                        choice.icon,
                        color: choice.danger ? colors.danger : colors.text,
                      ),
                title: Text(
                  choice.label,
                  style: texts.bodyLarge!.copyWith(
                    color: choice.danger ? colors.danger : null,
                  ),
                ),
                subtitle: choice.text == null
                    ? null
                    : Text(
                        choice.text!,
                        style: texts.bodyMedium!.copyWith(color: colors.muted),
                      ),
                onTap: () => Navigator.of(context).pop(choice.value),
              ),
          ],
        ),
      ),
    );
  },
);

/// Says at the bottom of the screen, for a moment, that something went
/// through. Errors stay on the page instead (`NoticeCard`).
void toast(BuildContext context, String text) {
  ScaffoldMessenger.of(context)
    ..hideCurrentSnackBar()
    ..showSnackBar(
      SnackBar(content: Text(text), duration: const Duration(seconds: 3)),
    );
}
