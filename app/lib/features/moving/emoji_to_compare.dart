// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import 'l10n/moving_localizations.dart';

/// The emoji that two phones show for the user to compare, in order, each
/// with its name: phones draw the same emoji differently.
class EmojiToCompare extends StatelessWidget {
  const EmojiToCompare({super.key, required this.emoji});

  /// The emoji.
  final List<VerificationEmoji> emoji;

  /// How wide one of them is with its name, as long as the phone does not
  /// ask for large text.
  static const double _width = 76;

  @override
  Widget build(BuildContext context) {
    final texts = MovingLocalizations.of(context);
    final styles = Theme.of(context).textTheme;
    final width = MediaQuery.textScalerOf(context).scale(1) * _width;
    return LayoutBuilder(
      builder: (context, constraints) {
        // Two at least, or comparing them would take a lot of scrolling.
        final columns = (constraints.maxWidth ~/ width).clamp(2, 4);
        return Wrap(
          alignment: WrapAlignment.center,
          runSpacing: Gaps.l,
          children: [
            for (final one in emoji)
              SizedBox(
                width: (constraints.maxWidth / columns).floorToDouble(),
                child: MergeSemantics(
                  child: Column(
                    spacing: Gaps.xs,
                    children: [
                      // Its name says all of it.
                      ExcludeSemantics(
                        child: Text(
                          one.symbol,
                          style: styles.displaySmall!.copyWith(
                            fontWeight: FontWeight.normal,
                          ),
                        ),
                      ),
                      WholeText(
                        texts.movingEmoji('${one.number}'),
                        style: styles.bodyMedium,
                        textAlign: TextAlign.center,
                      ),
                    ],
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}
