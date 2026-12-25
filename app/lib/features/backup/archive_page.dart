// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/backup.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../conversation/conversation_view.dart';
import '../conversation/message_texts.dart';
import 'backup_texts.dart';
import 'export_backup_page.dart';
import 'l10n/backup_localizations.dart';

/// The chats and channels in a backup file, to read them: apart from the
/// account on this phone, if there is one, and without the network.
class ArchivePage extends StatefulWidget {
  const ArchivePage({super.key, required this.archive});

  /// The archive, which stays open as long as this page.
  final ReadOnlyArchive archive;

  @override
  State<ArchivePage> createState() => _ArchivePageState();
}

class _ArchivePageState extends State<ArchivePage> {
  /// How many archives the app has opened.
  static int _opened = 0;

  /// Tells the conversations of this archive from those of the account and of
  /// other archives. They can have the same IDs, and so can the messages:
  /// whoever wrote the file chose them. The app keeps small pictures by these
  /// names, and must not show one of an archive in the account.
  final _name = 'archive ${_opened++}';

  final _load = UserAction();
  late final _info = widget.archive.info();
  late final _missing = widget.archive.missing();
  List<ArchivedConversation>? _conversations;

  @override
  void initState() {
    super.initState();
    _start();
  }

  @override
  void dispose() {
    _load.dispose();
    super.dispose();
  }

  Future<void> _start() => _load.run(() async {
    final conversations = await widget.archive.conversations();
    if (mounted) setState(() => _conversations = conversations);
  });

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    return UsirPage.custom(
      title: texts.backupArchive,
      banner: _ArchiveBanner(info: _info),
      actions: [
        IconButton(
          key: const Key('archive.export'),
          tooltip: texts.backupAgain,
          icon: const Icon(Icons.save_alt),
          onPressed: () => openPage<void>(
            context,
            ExportBackupPage.again(archive: widget.archive),
          ),
        ),
      ],
      body: ListenableBuilder(
        listenable: _load,
        builder: (context, _) => switch ((_conversations, _load.error)) {
          (final conversations?, _) => _contents(context, conversations),
          (_, final error?) => PageError(
            error: error,
            text: backupErrorText(context, error),
            onRetry: _start,
          ),
          _ => const PageLoading(),
        },
      ),
    );
  }

  /// The conversations, below what is not there of the file.
  Widget _contents(
    BuildContext context,
    List<ArchivedConversation> conversations,
  ) {
    final texts = BackupLocalizations.of(context);
    final notices = [
      if (_missing.damaged)
        NoticeCard(tone: Tone.warning, text: texts.backupArchivePart),
      if (_missing.leftOut > 0)
        NoticeCard(
          tone: Tone.warning,
          text: texts.backupArchiveLeftOut(_missing.leftOut),
        ),
      if (_missing.needsUpdate)
        NoticeCard(
          tone: Tone.warning,
          title: texts.backupImportedUpdate,
          text: texts.backupArchiveUpdate,
        ),
    ];
    return ContentWidth(
      child: CustomScrollView(
        slivers: [
          if (notices.isNotEmpty)
            SliverPadding(
              padding: const EdgeInsets.all(Gaps.l),
              sliver: SliverToBoxAdapter(
                child: Column(spacing: Gaps.m, children: notices),
              ),
            ),
          if (conversations.isEmpty)
            SliverFillRemaining(
              hasScrollBody: false,
              child: PagePlaceholder(
                icon: Icons.inbox_outlined,
                title: texts.backupArchiveEmpty,
              ),
            )
          else ...[
            SliverList.separated(
              itemCount: conversations.length,
              itemBuilder: (context, index) =>
                  _row(context, conversations[index]),
              separatorBuilder: (context, index) => const ListRowDivider(),
            ),
            SliverPadding(
              padding: EdgeInsets.only(
                bottom: MediaQuery.paddingOf(context).bottom,
              ),
            ),
          ],
        ],
      ),
    );
  }

  Widget _row(BuildContext context, ArchivedConversation conversation) {
    final community = nameLine(conversation.communityName);
    final isChannel = conversation.kind == ArchivedKind.channel;
    return ListRow(
      key: Key('archive.${conversation.conversationId}'),
      leading: Avatar(
        // The channels of a community look alike.
        id: (isChannel ? community : null) ?? conversation.conversationId,
        name: isChannel ? community : nameLine(conversation.name),
        kind: isChannel ? AvatarKind.community : AvatarKind.person,
        size: ListRow.leadingSize,
      ),
      title: _nameOf(context, conversation),
      time: switch (conversation.lastActivityAtMs) {
        null => null,
        final time => listTime(
          context,
          DateTime.fromMillisecondsSinceEpoch(time),
        ),
      },
      line: switch (conversation.kind) {
        ArchivedKind.chat => TextSpan(
          text: BackupLocalizations.of(context).backupArchiveChat,
        ),
        ArchivedKind.channel =>
          community == null ? null : TextSpan(text: community),
      },
      onTap: () => openPage<void>(
        context,
        _ArchivedConversationPage(
          archive: widget.archive,
          archiveName: _name,
          info: _info,
          conversation: conversation,
        ),
      ),
    );
  }

  /// What the app calls [conversation].
  static String _nameOf(
    BuildContext context,
    ArchivedConversation conversation,
  ) =>
      nameLine(conversation.name) ??
      BackupLocalizations.of(context).backupArchiveNameless;
}

/// The messages of one chat or channel in an archive.
class _ArchivedConversationPage extends StatelessWidget {
  const _ArchivedConversationPage({
    required this.archive,
    required this.archiveName,
    required this.info,
    required this.conversation,
  });

  final ReadOnlyArchive archive;
  final String archiveName;
  final BackupInfo info;
  final ArchivedConversation conversation;

  @override
  Widget build(BuildContext context) {
    final id = conversation.conversationId;
    return UsirPage.custom(
      title: _ArchivePageState._nameOf(context, conversation),
      subtitle: switch (nameLine(conversation.communityName)) {
        null => null,
        final community => Text(community),
      },
      banner: _ArchiveBanner(info: info),
      body: ConversationView(
        key: ValueKey(id),
        id: '$archiveName/$id',
        open: (_) => archive.openConversation(conversationId: id),
        start: const WindowStart.latest(),
        showsSenders: conversation.kind == ArchivedKind.channel,
        describe: _describe,
        writes: false,
      ),
    );
  }
}

/// What to tell the user about an error with a message of an archive. Nothing
/// brings a damaged file once more.
String _describe(BuildContext context, UsirError error) =>
    error.code == CoreErrorCodes.archiveFileDamaged
    ? BackupLocalizations.of(context).backupArchiveFileDamaged
    : fileErrorText(context, error);

/// Stands on every page of an archive: that it is one, of which account, and
/// from when. A tap says what that means.
class _ArchiveBanner extends StatelessWidget {
  const _ArchiveBanner({required this.info});

  final BackupInfo info;

  @override
  Widget build(BuildContext context) {
    final texts = BackupLocalizations.of(context);
    return StatusBanner(
      key: const Key('archive.banner'),
      tone: Tone.info,
      text: texts.backupArchiveOf(
        fullTime(
          context,
          DateTime.fromMillisecondsSinceEpoch(info.createdAtMs),
        ),
        info.userId,
      ),
      onTap: () => tell(
        context,
        title: texts.backupArchive,
        text: texts.backupArchiveText,
      ),
    );
  }
}
