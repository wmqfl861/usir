// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'l10n/communities_localizations.dart';

/// The field above a long list in which the user types whom or what they look
/// for. The page builds the list on [words], and has the field scroll with it,
/// such as in a [SliverFindField]: beside a keyboard there may not be room for
/// more than the field.
class FindField extends StatelessWidget {
  const FindField({
    super.key,
    required this.name,
    required this.controller,
    required this.hint,
  });

  /// Names the list, for the keys of the field and of the button in it.
  final String name;

  /// What the user types.
  final TextEditingController controller;

  /// What they can look for.
  final String hint;

  /// What the user looks for in [controller], in small letters; empty for
  /// everything.
  static String words(TextEditingController controller) =>
      controller.text.trim().toLowerCase();

  /// What is found begins below the field, however far down the user was.
  static void _toFound(BuildContext context) =>
      Scrollable.ensureVisible(context);

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.s, Gaps.l, Gaps.s),
    child: ListenableBuilder(
      listenable: controller,
      builder: (context, _) => HintedField(
        hint: hint,
        controller: controller,
        hasIcon: true,
        field: (hint) => TextField(
          key: Key('$name.find'),
          controller: controller,
          textInputAction: TextInputAction.search,
          onChanged: (_) => _toFound(context),
          decoration: InputDecoration(
            hintText: hint,
            prefixIcon: const Icon(Icons.search),
            suffixIcon: controller.text.isEmpty
                ? null
                : IconButton(
                    key: Key('$name.clear'),
                    tooltip: CommunitiesLocalizations.of(context)
                        .communitiesFindClear,
                    icon: const Icon(Icons.close),
                    onPressed: () {
                      controller.clear();
                      _toFound(context);
                    },
                  ),
          ),
        ),
      ),
    ),
  );
}

/// A [FindField] in the list itself, above the rest of it. It goes when the
/// user scrolls down, and comes back when they scroll up, wherever they are.
class SliverFindField extends StatelessWidget {
  const SliverFindField({super.key, required this.field});

  /// The field.
  final Widget field;

  @override
  Widget build(BuildContext context) => SliverFloatingHeader(
    // The list goes on below it.
    child: ColoredBox(
      color: Theme.of(context).scaffoldBackgroundColor,
      child: field,
    ),
  );
}
