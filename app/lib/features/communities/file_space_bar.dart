// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:ui';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../common/common.dart';
import 'l10n/communities_localizations.dart';

/// What the app says about a [FileSpace].
extension FileSpaceTexts on FileSpace {
  /// How much of it is taken, from 0 to 1.
  double get part =>
      limitBytes <= BigInt.zero ? 1 : clampDouble(usedBytes / limitBytes, 0, 1);

  /// Whether nothing goes in any more.
  bool get full => usedBytes >= limitBytes;

  /// The numbers.
  String text(BuildContext context) => CommunitiesLocalizations.of(context)
      .communitiesFilesSpace(
        byteSize(context, usedBytes.toInt()),
        byteSize(context, limitBytes.toInt()),
      );
}

/// How much of the space for the files of a community is taken, in words and
/// as a bar. A tap explains it, or opens what the page has to say about it.
class FileSpaceBar extends StatelessWidget {
  const FileSpaceBar({super.key, required this.space, this.onOpen});

  /// The space.
  final FileSpace space;

  /// Opens the page about it, for those who have one.
  final VoidCallback? onOpen;

  /// From how much on it stands out.
  static const _nearlyFull = 0.9;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final tone = space.full
        ? Tone.danger
        : space.part >= _nearlyFull
        ? Tone.warning
        : null;
    final onOpen = this.onOpen;
    return Material(
      color: colors.surface,
      child: CoreValue(
        stream: (core) => core.sessionState(),
        builder: (context, session) => MergeSemantics(
          child: Semantics(
            button: true,
            child: InkWell(
              key: const Key('files.space'),
              onTap:
                  onOpen ??
                  () => tell(
                    context,
                    title: CommunitiesLocalizations.of(context)
                        .communitiesFilesSpaceTitle,
                    text: spaceText(context, space, session?.userId ?? ''),
                  ),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: Gaps.l,
                  vertical: Gaps.m,
                ),
                child: Row(
                  spacing: Gaps.m,
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        spacing: Gaps.s,
                        children: [
                          Text(
                            space.text(context),
                            style: Theme.of(context).textTheme.bodyMedium!
                                .copyWith(
                                  color: tone?.ink(colors) ?? colors.muted,
                                ),
                          ),
                          LinearProgressIndicator(
                            value: space.part,
                            minHeight: 4,
                            borderRadius: BorderRadius.circular(2),
                            color: tone?.ink(colors) ?? colors.accent,
                            backgroundColor: colors.line,
                          ),
                        ],
                      ),
                    ),
                    Icon(
                      onOpen == null ? Icons.info_outline : Icons.chevron_right,
                      color: colors.outline,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// What counts in [space], for the account [userId], whose server it is on.
String spaceText(BuildContext context, FileSpace space, String userId) =>
    CommunitiesLocalizations.of(context).communitiesFilesSpaceText(
      serverOfAccount(userId),
      byteSize(context, space.limitBytes.toInt()),
    );
