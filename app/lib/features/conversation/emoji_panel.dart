// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'emoji.dart';
import 'l10n/conversation_localizations.dart';

/// The emoji in place of the keyboard. A tap writes one where the cursor is.
class EmojiPanel extends StatefulWidget {
  const EmojiPanel({super.key, required this.onChosen, required this.onDelete});

  /// Called with the emoji that the user taps.
  final ValueChanged<String> onChosen;

  /// Deletes the character before the cursor.
  final VoidCallback onDelete;

  @override
  State<EmojiPanel> createState() => _EmojiPanelState();
}

class _EmojiPanelState extends State<EmojiPanel> {
  EmojiGroup _group = EmojiGroup.faces;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final emoji = _group.emoji;
    return LayoutBuilder(
      builder: (context, room) => Column(
        children: [
          Expanded(
            child: GridView.builder(
              key: ValueKey(_group),
              padding: const EdgeInsets.symmetric(horizontal: Gaps.s),
              gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
                maxCrossAxisExtent: 56,
                mainAxisExtent: minTapHeight,
              ),
              itemCount: emoji.length,
              itemBuilder: (context, index) => InkWell(
                key: Key('emoji.${emoji[index]}'),
                borderRadius: BorderRadius.circular(Corners.medium),
                onTap: () => widget.onChosen(emoji[index]),
                child: Center(
                  child: Text(
                    emoji[index],
                    // They are pictures, and have to fit into the grid.
                    textScaler: TextScaler.noScaling,
                    style: const TextStyle(fontSize: 26, height: 1.2),
                  ),
                ),
              ),
            ),
          ),
          // While the keyboard slides away there is no room for them at first.
          if (room.maxHeight >= minTapHeight)
            Row(
              children: [
                for (final group in EmojiGroup.values)
                  Expanded(
                    child: IconButton(
                      key: Key('emojiGroup.${group.name}'),
                      tooltip: group.label(context),
                      isSelected: group == _group,
                      color: colors.muted,
                      icon: Icon(
                        group.icon,
                        color: group == _group ? colors.accent : null,
                      ),
                      onPressed: () => setState(() => _group = group),
                    ),
                  ),
                Expanded(
                  child: IconButton(
                    key: const Key('emoji.delete'),
                    tooltip: ConversationLocalizations.of(context)
                        .conversationBackspace,
                    icon: const Icon(Icons.backspace_outlined),
                    onPressed: widget.onDelete,
                  ),
                ),
              ],
            ),
        ],
      ),
    );
  }
}
