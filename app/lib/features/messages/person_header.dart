// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';

/// Who a page is about: a large picture, the name and a line below it.
class PersonHeader extends StatelessWidget {
  const PersonHeader({
    super.key,
    required this.avatar,
    required this.name,
    this.line,
  });

  /// The picture, [avatarSize] wide.
  final Widget avatar;

  /// The name.
  final String name;

  /// Where the person is from, or how they and the user found each other.
  final String? line;

  /// The width of [avatar].
  static const double avatarSize = 72;

  @override
  Widget build(BuildContext context) {
    final styles = Theme.of(context).textTheme;
    return MergeSemantics(
      child: Column(
        children: [
          avatar,
          const SizedBox(height: Gaps.m),
          Text(name, style: styles.headlineSmall, textAlign: TextAlign.center),
          if (line case final line?)
            Padding(
              padding: const EdgeInsets.only(top: Gaps.xs),
              child: Text(
                line,
                textAlign: TextAlign.center,
                style: styles.bodyMedium!.copyWith(
                  color: UsirColors.of(context).muted,
                ),
              ),
            ),
        ],
      ),
    );
  }
}
