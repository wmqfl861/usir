// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/settings.dart';
import '../../core_api/generated/api/task.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../account/read_only_page.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';
import 'storage_page.dart';

/// Deletes the pictures and files of [conversations] from this phone: the
/// user picks which kinds, and is told that some of them are gone for good
/// before it begins. Closes with true once they are deleted, and with false
/// when the user stopped that half way.
class ClearFilesPage extends StatefulWidget {
  const ClearFilesPage({super.key, required this.conversations});

  /// One conversation, or all of them.
  final List<ConversationStorage> conversations;

  @override
  State<ClearFilesPage> createState() => _ClearFilesPageState();
}

class _ClearFilesPageState extends State<ClearFilesPage> {
  final _clear = UserTask();
  bool _pictures = true;
  bool _files = true;

  int get _picturesBytes => widget.conversations.fold(
    0,
    (sum, conversation) => sum + conversation.picturesBytes,
  );

  int get _filesBytes => widget.conversations.fold(
    0,
    (sum, conversation) => sum + conversation.filesBytes,
  );

  /// What goes when the user goes on.
  int get _bytes =>
      (_pictures ? _picturesBytes : 0) + (_files ? _filesBytes : 0);

  @override
  void dispose() {
    _clear.dispose();
    super.dispose();
  }

  Future<void> _go(SessionState? session) async {
    final texts = MeLocalizations.of(context);
    final settings = CoreScope.of(context).settings();
    final sure = await confirm(
      context,
      title: texts.meClearSure(byteSize(context, _bytes)),
      text: _whatIsLost(texts, session),
      confirmLabel: texts.meClearConfirm,
      danger: true,
    );
    if (!sure || !mounted) return;
    final isDone = await _clear.run(() async {
      final task = await settings.clearFiles(
        conversationIds: [
          for (final conversation in widget.conversations)
            conversation.conversationId,
        ],
        pictures: _pictures,
        files: _files,
      );
      await _clear.follow(
        task.wait(),
        progress: task.progress(),
        stop: task.cancel,
      );
    });
    if (mounted && _clear.error == null) closePageOf(context, isDone);
  }

  /// What cannot be fetched again. A phone that is not logged in can fetch
  /// nothing.
  static String _whatIsLost(MeLocalizations texts, SessionState? session) =>
      switch (session) {
        SessionState(isLoggedIn: false, :final reason) =>
          canLogInAgain(reason)
              ? texts.meClearSureLoggedOut
              : texts.meClearSureGone,
        _ => texts.meClearSureText,
      };

  @override
  Widget build(BuildContext context) =>
      CoreValue(stream: (core) => core.sessionState(), builder: _page);

  Widget _page(BuildContext context, SessionState? session) {
    final texts = MeLocalizations.of(context);
    return ListenableBuilder(
      listenable: _clear,
      builder: (context, _) => PopScope(
        // Whoever leaves in between does not learn how far it came.
        canPop: !_clear.running,
        child: StepPage(
          heading: texts.meClearHeading,
          intro: switch (widget.conversations) {
            [final conversation] => texts.meClearIntro(
              storedName(context, conversation),
            ),
            _ => texts.meClearIntroAll,
          },
          actions: [
            if (_clear.running)
              UsirButton(
                key: const Key('clear.stop'),
                label: texts.meClearStop,
                rank: ButtonRank.secondary,
                onPressed: _clear.canStop ? _clear.stop : null,
              )
            else
              UsirButton(
                key: const Key('clear.go'),
                label: texts.meClearGo(byteSize(context, _bytes)),
                danger: true,
                onPressed: _bytes == 0 ? null : () => _go(session),
              ),
          ],
          children: [
            Section(
              children: [
                if (_picturesBytes > 0)
                  CheckRow(
                    key: const Key('clear.pictures'),
                    title: texts.meClearPictures,
                    subtitle: byteSize(context, _picturesBytes),
                    value: _pictures,
                    onChanged: _clear.running
                        ? null
                        : (value) => setState(() => _pictures = value),
                  ),
                if (_filesBytes > 0)
                  CheckRow(
                    key: const Key('clear.files'),
                    title: texts.meClearFiles,
                    subtitle: byteSize(context, _filesBytes),
                    value: _files,
                    onChanged: _clear.running
                        ? null
                        : (value) => setState(() => _files = value),
                  ),
              ],
            ),
            if (_clear.running)
              ProgressLine(
                label: texts.meClearing,
                value: _clear.part,
                detail: switch (_clear.progress) {
                  TaskProgress(:final done, :final total?) =>
                    texts.meClearingFiles(done.toInt(), total.toInt()),
                  _ => null,
                },
              ),
            if (_clear.error case final error?) ErrorNotice(error: error),
          ],
        ),
      ),
    );
  }
}
