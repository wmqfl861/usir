// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import 'l10n/conversation_localizations.dart';
import 'message_texts.dart';

/// What the user can send besides text.
enum AttachSource {
  /// Pictures from the photo library.
  pictures(Icons.photo_outlined),

  /// A file from anywhere on the phone.
  file(Icons.insert_drive_file_outlined);

  const AttachSource(this.icon);

  /// A picture of it.
  final IconData icon;

  /// Its name.
  String label(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    return switch (this) {
      AttachSource.pictures => texts.conversationPictures,
      AttachSource.file => texts.conversationFiles,
    };
  }
}

/// What the user can send besides text, in place of the keyboard, and which
/// way a file would go now.
class AttachPanel extends StatelessWidget {
  const AttachPanel({
    super.key,
    required this.route,
    required this.inChannel,
    required this.busy,
    required this.onChosen,
  });

  /// Which way a file would go now; without an answer nobody knows.
  final Future<FileRoute?>? route;

  /// Whether the conversation is a channel.
  final bool inChannel;

  /// What the phone fetches now.
  final AttachSource? busy;

  /// Lets the user choose what to send.
  final ValueChanged<AttachSource> onChosen;

  @override
  Widget build(BuildContext context) => ListView(
    padding: const EdgeInsets.all(Gaps.l),
    children: [
      Wrap(
        spacing: Gaps.l,
        runSpacing: Gaps.l,
        children: [
          for (final source in AttachSource.values)
            _SourceButton(
              source: source,
              busy: source == busy,
              onPressed: busy == null ? () => onChosen(source) : null,
            ),
        ],
      ),
      FutureBuilder(
        future: route,
        builder: (context, answer) => switch (answer.data) {
          null => const SizedBox.shrink(),
          final route => Padding(
            padding: const EdgeInsets.only(top: Gaps.l),
            child: Text(
              routeText(context, route, inChannel: inChannel),
              key: const Key('attach.route'),
              style: Theme.of(context).textTheme.bodySmall!
                  .copyWith(color: UsirColors.of(context).muted),
            ),
          ),
        },
      ),
    ],
  );
}

class _SourceButton extends StatelessWidget {
  const _SourceButton({
    required this.source,
    required this.busy,
    required this.onPressed,
  });

  final AttachSource source;
  final bool busy;
  final VoidCallback? onPressed;

  static const _size = 60.0;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    return Semantics(
      container: true,
      button: true,
      enabled: onPressed != null,
      child: InkWell(
        key: Key('attach.${source.name}'),
        borderRadius: BorderRadius.circular(Corners.medium),
        onTap: onPressed,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minWidth: _size + Gaps.l),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            spacing: Gaps.xs,
            children: [
              Container(
                width: _size,
                height: _size,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  color: colors.page,
                  borderRadius: BorderRadius.circular(Corners.medium),
                ),
                child: busy
                    ? SizedBox.square(
                        dimension: 24,
                        child: CircularProgressIndicator(
                          strokeWidth: 2,
                          semanticsLabel: ConversationLocalizations.of(context)
                              .conversationReading,
                        ),
                      )
                    : Icon(source.icon, size: 28, color: colors.text),
              ),
              Text(
                source.label(context),
                style: Theme.of(context).textTheme.bodySmall!
                    .copyWith(color: colors.muted),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
