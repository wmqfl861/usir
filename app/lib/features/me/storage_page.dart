// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../shell/connection_watch.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_texts.dart';
import '../messages/l10n/messages_localizations.dart';
import 'clear_files_page.dart';
import 'l10n/me_localizations.dart';

/// What the pictures, videos and files of [conversations] take up.
int storedBytes(Iterable<ConversationStorage> conversations) =>
    conversations.fold(
      0,
      (sum, conversation) =>
          sum + conversation.picturesBytes + conversation.filesBytes,
    );

/// The name of the person or the channel that [conversation] is of.
String storedName(BuildContext context, ConversationStorage conversation) =>
    nameLine(conversation.name) ??
    switch (conversation.kind) {
      StoredKind.chat => MessagesLocalizations.of(context).messagesNameless,
      StoredKind.channel => communityName(context, conversation.communityName),
    };

/// What takes up space on this phone, and the ways to clear what is not the
/// messages themselves.
class StoragePage extends StatefulWidget {
  const StoragePage({super.key});

  @override
  State<StoragePage> createState() => _StoragePageState();
}

class _StoragePageState extends State<StoragePage> {
  final _load = UserAction();
  final _clearCache = UserAction();
  bool _asked = false;
  StorageUse? _use;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_asked) return;
    _asked = true;
    _reload();
  }

  @override
  void dispose() {
    _load.dispose();
    _clearCache.dispose();
    super.dispose();
  }

  /// Counts again, which can take seconds; what was there before stays on
  /// the page meanwhile.
  Future<void> _reload() => _load.run(() async {
    final use = await CoreScope.of(context).settings().storageUse();
    if (mounted) setState(() => _use = use);
  });

  Future<void> _onClearCache() async {
    final settings = CoreScope.of(context).settings();
    if (!await _clearCache.run(settings.clearCache) || !mounted) return;
    toast(context, MeLocalizations.of(context).meStorageCacheCleared);
    await _reload();
  }

  Future<void> _clear(List<ConversationStorage> conversations) async {
    final isDone = await openPage<bool>(
      context,
      ClearFilesPage(conversations: conversations),
    );
    if (!mounted) return;
    if (isDone ?? false) toast(context, MeLocalizations.of(context).meCleared);
    // Also when they stopped it half way.
    await _reload();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_load, _clearCache]),
    builder: (context, _) {
      final title = MeLocalizations.of(context).meStorage;
      final use = _use;
      if (use == null) {
        return UsirPage.custom(
          title: title,
          body: switch (_load.error) {
            final error? => PageError(error: error, onRetry: _reload),
            null => const PageLoading(),
          },
        );
      }
      return LoggedInValue(
        builder: (context, loggedIn) => UsirPage(
          title: title,
          children: _sections(context, use, loggedIn: loggedIn),
        ),
      );
    },
  );

  List<Widget> _sections(
    BuildContext context,
    StorageUse use, {
    required bool loggedIn,
  }) {
    final texts = MeLocalizations.of(context);
    final conversations = use.conversations;
    return [
      if (ConnectionWatch.gapOf(context) == Connection.storageFull)
        NoticeCard(
          key: const Key('storage.full'),
          tone: Tone.warning,
          title: texts.meStorageFull,
          text: texts.meStorageFullText,
        ),
      if (_load.error ?? _clearCache.error case final error?)
        ErrorNotice(error: error),
      Section(
        title: texts.meStorageHere,
        children: [
          SectionRow(
            title: texts.meStorageMessages,
            subtitle: texts.meStorageMessagesText,
            value: byteSize(context, use.messagesBytes),
          ),
          SectionRow(
            title: texts.meStorageFiles,
            value: byteSize(context, storedBytes(conversations)),
          ),
          SectionRow(
            title: texts.meStorageCache,
            subtitle: loggedIn
                ? texts.meStorageCacheText
                : texts.meStorageCacheLoggedOut,
            value: byteSize(context, use.cacheBytes),
            trailing: use.cacheBytes == 0
                ? null
                : UsirButton(
                    key: const Key('storage.clearCache'),
                    label: texts.meStorageClearCache,
                    rank: ButtonRank.plain,
                    expand: false,
                    busy: _clearCache.running,
                    onPressed: _onClearCache,
                  ),
          ),
        ],
      ),
      Section(
        title: texts.meStorageByChat,
        children: conversations.isEmpty
            ? [SectionRow(title: texts.meStorageNone)]
            : [
                if (conversations.length > 1)
                  SectionRow(
                    key: const Key('storage.all'),
                    leading: const Icon(Icons.select_all),
                    title: texts.meStorageAll,
                    value: byteSize(context, storedBytes(conversations)),
                    onTap: () => _clear(conversations),
                  ),
                for (final conversation in conversations)
                  _row(context, conversation),
              ],
      ),
    ];
  }

  Widget _row(BuildContext context, ConversationStorage conversation) {
    final isChannel = conversation.kind == StoredKind.channel;
    return SectionRow(
      key: Key('storage.${conversation.conversationId}'),
      leading: Icon(isChannel ? Icons.tag : Icons.chat_bubble_outline),
      title: storedName(context, conversation),
      subtitle: isChannel
          ? communityName(context, conversation.communityName)
          : null,
      value: byteSize(context, storedBytes([conversation])),
      onTap: () => _clear([conversation]),
    );
  }
}
