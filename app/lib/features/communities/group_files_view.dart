// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../community_admin/file_usage_page.dart';
import '../conversation/conversation_host.dart';
import '../conversation/conversation_view.dart';
import '../conversation/file_names.dart';
import '../conversation/image_page.dart';
import '../conversation/l10n/conversation_localizations.dart';
import '../conversation/loaded_window.dart';
import '../conversation/message_texts.dart';
import '../conversation/opened_conversation.dart';
import '../conversation/timeline_lines.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'file_row.dart';
import 'file_space_bar.dart';
import 'group_file_list.dart';
import 'l10n/communities_localizations.dart';
import 'member_page.dart';

/// The group files of a community, the latest first, and what the user can do
/// with them: the body of a page.
class GroupFilesView extends StatelessWidget {
  const GroupFilesView({
    super.key,
    required this.community,
    required this.channel,
    this.wait,
  }) : only = null,
       none = null;

  /// Those of the files that [only] picks, for looking after them: without
  /// the space, and without a way to upload. [none] shows when there are none.
  const GroupFilesView.only({
    super.key,
    required this.community,
    required this.channel,
    required bool Function(MessageView file) this.only,
    required Widget this.none,
  }) : wait = null;

  /// The community.
  final CommunityView community;

  /// Its channel for files.
  final ChannelView channel;

  /// What a member waits for before they are in the channel.
  final ({String title, String text})? wait;

  /// Which of the files show; all of them by default.
  final bool Function(MessageView file)? only;

  /// What shows when [only] picks none.
  final Widget? none;

  @override
  Widget build(BuildContext context) => OpenedCommunity(
    communityId: community.communityId,
    builder: (context, opened) => OpenedConversation(
      open: (_) => opened.openChannel(key: channel.key),
      describe: memberErrorText,
      builder: (context, conversation) => _GroupFiles(
        key: ObjectKey(conversation),
        opened: opened,
        conversation: conversation,
        view: this,
      ),
    ),
  );
}

class _GroupFiles extends StatefulWidget {
  const _GroupFiles({
    super.key,
    required this.opened,
    required this.conversation,
    required this.view,
  });

  final Community opened;
  final Conversation conversation;
  final GroupFilesView view;

  @override
  State<_GroupFiles> createState() => _GroupFilesState();
}

class _GroupFilesState extends State<_GroupFiles>
    with WidgetsBindingObserver
    implements FileHost {
  late final _list = GroupFileList(widget.opened);
  late final StreamSubscription<ConversationState> _states;
  ConversationState? _state;
  final _scroll = ScrollController();

  final _uploading = UserAction();

  /// What the user does with each file, by message: one does not wait for the
  /// other.
  final _actions = <String, UserAction>{};

  /// As much of the name of a file as a question holds.
  static const _nameLength = 40;

  /// The largest file that the server takes, in bytes; `null` while nobody
  /// knows.
  int? _largest;

  /// The message up to which the channel is read, and whether that is being
  /// found out.
  String? _read;
  bool _reading = false;
  bool _resumed = true;
  bool _onTop = true;

  @override
  Conversation get conversation => widget.conversation;

  @override
  String get conversationId => widget.view.channel.roomId ?? '';

  CommunityView get _community => widget.view.community;

  bool get _member => _community.state is CommunityState_Member;

  bool get _manages => _community.actions.contains(CommunityAction.manageFiles);

  /// Whether this shows all of the files, and is the place to upload.
  bool get _whole => widget.view.only == null;

  @override
  void initState() {
    super.initState();
    _states = conversation.state().listen((state) {
      setState(() => _state = state);
      _noteRead();
    });
    final state = WidgetsBinding.instance.lifecycleState;
    _resumed = state == null || state == AppLifecycleState.resumed;
    WidgetsBinding.instance.addObserver(this);
    if (_whole && _member) unawaited(_askLargest());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _onTop = ModalRoute.isCurrentOf(context) ?? true;
    _noteRead();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _resumed = state == AppLifecycleState.resumed;
    // The day may be another one since.
    if (_resumed) setState(() {});
    _noteRead();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    unawaited(_states.cancel());
    _list.dispose();
    _scroll.dispose();
    _uploading.dispose();
    for (final action in _actions.values) {
      action.dispose();
    }
    super.dispose();
  }

  @override
  String describe(BuildContext context, UsirError error) =>
      memberErrorText(context, error);

  // What the user has seen.

  void _noteRead() {
    if (_reading || !_resumed || !_onTop || !_whole) return;
    if ((_state?.unread ?? 0) > 0) unawaited(_markRead());
  }

  /// The user has seen what there is. The list alone does not say up to
  /// where that is: what was deleted, or is no file, is not in it.
  Future<void> _markRead() async {
    _reading = true;
    var marked = false;
    LoadedWindow? window;
    try {
      window = LoadedWindow(
        await conversation.openWindow(start: const WindowStart.latest()),
      );
      await window.ready;
      final last = window.last?.messageId;
      if (mounted && last != null && last != _read) {
        _read = last;
        await conversation.markRead(messageId: last);
        marked = true;
      }
    } on UsirError {
      // The next one counts.
    } finally {
      window?.dispose();
      _reading = false;
    }
    // More may have come meanwhile.
    if (marked && mounted) _noteRead();
  }

  // What the user does.

  Future<void> _askLargest() async {
    try {
      final route = await conversation.fileRoute();
      if (mounted) setState(() => _largest = route.maxBytes?.toInt());
    } on UsirError {
      // Then the server says so when a file is too large.
    }
  }

  Future<void> _onUpload() async {
    final system = SystemScope.of(context);
    var sent = false;
    await _uploading.run(() async {
      if (_largest == null) await _askLargest();
      final largest = _largest;
      final copy = await system.newFile();
      try {
        final name = await system.pickFile(to: copy, limit: largest);
        if (name != null && mounted) sent = await _send(copy, name);
      } on UsirError catch (error) {
        throw error.code == SystemErrorCodes.fileTooLarge
            ? _tooLarge(largest)
            : error;
      } finally {
        // From then on it is the core library's.
        if (!sent) await system.deleteFile(copy);
      }
    });
    // The new one is the first.
    if (sent && mounted && _scroll.hasClients) {
      unawaited(
        _scroll.animateTo(
          0,
          duration: const Duration(milliseconds: 250),
          curve: Curves.easeOut,
        ),
      );
    }
  }

  /// Sends the file [name], of which there is a [copy]. A picture goes
  /// without the place where it was taken; where that cannot be taken out,
  /// the user decides. False when they do not want it then.
  Future<bool> _send(String copy, String name) async {
    Future<void> send(NewContent content) =>
        conversation.send(message: NewMessage(content: content));
    if (isReadablePicture(name)) {
      try {
        await send(NewContent.image(path: copy, original: true, name: name));
        return true;
      } on UsirError catch (error) {
        if (error.kind != ErrorKind.invalidInput) rethrow;
        // It is not what its name says.
      }
      if (!await _agreesToSendAsItIs(name)) return false;
    } else if (mayTellWhere(name) && !await _agreesToSendAsItIs(name)) {
      return false;
    }
    await send(NewContent.file(path: copy, name: name));
    return true;
  }

  Future<bool> _agreesToSendAsItIs(String name) async {
    if (!mounted) return false;
    final texts = CommunitiesLocalizations.of(context);
    return await confirm(
      context,
      title: texts.communitiesFilesAsItIs(
        cutFileName(fileName(context, name), _nameLength),
      ),
      text: texts.communitiesFilesAsItIsText,
      confirmLabel: texts.communitiesFilesAsItIsConfirm,
    );
  }

  /// The file is larger than the server takes, as the server itself says it.
  static UsirError _tooLarge(int? largest) => UsirError(
    kind: ErrorKind.invalidInput,
    code: UsirErrorCodes.mediaTooLarge,
    message: 'the file is larger than the server takes',
    params: ErrorParams(maxBytes: largest),
  );

  UserAction _actionOf(MessageView file) =>
      _actions.putIfAbsent(file.messageId, UserAction.new);

  @override
  void download(MessageView message) =>
      _do(message, () => conversation.download(messageId: message.messageId));

  @override
  void cancelDownload(MessageView message) => _do(
    message,
    () => conversation.cancelDownload(messageId: message.messageId),
  );

  void _do(MessageView file, Future<void> Function() action) =>
      unawaited(_actionOf(file).run(action));

  Future<void> _onCommand(MessageView file, FileCommand command) async {
    final id = file.messageId;
    switch (command) {
      case FileCommand.look:
        await openPage<void>(
          context,
          MessageImagePage(message: file, messages: _list, host: this),
        );
      case FileCommand.download:
        download(file);
      case FileCommand.stopDownload:
        cancelDownload(file);
      case FileCommand.save:
        await _save(file);
      case FileCommand.uploadAgain:
        _do(file, () => conversation.sendNow(messageId: id));
      case FileCommand.stopUpload || FileCommand.forgetUpload:
        // Nobody has it yet: there is nothing to ask.
        _do(file, () => conversation.recall(messageId: id));
      case FileCommand.person:
        if (file.sender case final sender?) _openPerson(sender);
      case FileCommand.delete:
        await _delete(file);
    }
  }

  void _openPerson(MessageSender sender) => unawaited(
    openPage<void>(
      context,
      MemberPage(
        communityId: _community.communityId,
        memberId: sender.memberId,
        name: sender.name,
      ),
    ),
  );

  Future<void> _save(MessageView file) async {
    final system = SystemScope.of(context);
    final saved = CommunitiesLocalizations.of(context).communitiesFilesSaved;
    final name = fileName(context, attachmentOf(file.content)?.name);
    var kept = false;
    await _actionOf(file).run(() async {
      final path = await system.newFile();
      try {
        await conversation.exportAttachment(
          messageId: file.messageId,
          path: path,
        );
        kept = await system.keepFile(path, name: name);
      } finally {
        await system.deleteFile(path);
      }
    });
    if (kept && mounted) toast(context, saved);
  }

  Future<void> _delete(MessageView file) async {
    final texts = CommunitiesLocalizations.of(context);
    final sure = await confirm(
      context,
      title: texts.communitiesFilesDeleteTitle(
        cutFileName(
          fileName(context, attachmentOf(file.content)?.name),
          _nameLength,
        ),
      ),
      text: texts.communitiesFilesDeleteText,
      confirmLabel: ConversationLocalizations.of(context).conversationDelete,
      danger: true,
    );
    if (!sure || !mounted) return;
    final id = file.messageId;
    final gone = await _actionOf(file).run(
      () => file.outgoing
          ? conversation.recall(messageId: id)
          : conversation.delete(messageId: id),
    );
    if (gone && mounted) toast(context, texts.communitiesFilesDeleted);
  }

  Future<void> _openMenu(MessageView file, List<FileCommand> commands) async {
    final texts = CommunitiesLocalizations.of(context);
    final attachment = attachmentOf(file.content);
    final chosen = await choose<FileCommand>(
      context,
      title: [
        hiddenFileText(context, file.content) ??
            fileName(context, attachment?.name),
        if (file.content is! MessageContent_Unvouched)
          texts.communitiesFilesUploaded(
            file.outgoing
                ? ConversationLocalizations.of(context).conversationMe
                : memberName(context, file.sender?.name),
            fullTime(
              context,
              DateTime.fromMillisecondsSinceEpoch(file.sentAtMs),
            ),
          ),
      ].join('\n'),
      choices: [
        for (final command in commands)
          Choice(
            value: command,
            label: command.label(context, file),
            icon: command.icon,
            danger: command == FileCommand.delete,
          ),
      ],
    );
    if (chosen != null && mounted) await _onCommand(file, chosen);
  }

  // What it looks like.

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) => ListenableBuilder(
      listenable: _list,
      builder: (context, _) => Column(
        children: [
          Expanded(child: _content(context)),
          ActionProblem(action: _uploading, describe: describe),
          if (_whole)
            ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: constraints.maxHeight * 0.6,
              ),
              child: SingleChildScrollView(child: _bottom(context)),
            ),
        ],
      ),
    ),
  );

  Widget _content(BuildContext context) {
    final only = widget.view.only;
    final all = _list.files;
    if (all == null) return const PageLoading();
    final files = only == null ? all : all.where(only).toList();
    final space = _whole && _member ? _list.space : null;
    return ContentWidth(
      child: CustomScrollView(
        controller: _scroll,
        slivers: [
          if (space != null)
            SliverToBoxAdapter(
              child: Padding(
                padding: const EdgeInsets.only(bottom: Gaps.s),
                child: FileSpaceBar(
                  space: space,
                  onOpen: _manages ? _openUsage : null,
                ),
              ),
            ),
          if (files.isEmpty)
            SliverFillRemaining(child: _nothing(context))
          else ...[
            SliverList.separated(
              itemCount: files.length,
              itemBuilder: (context, index) => _row(context, files, index),
              separatorBuilder: (context, index) => const ListRowDivider(),
            ),
            SliverToBoxAdapter(child: _older(context)),
          ],
          SliverPadding(
            padding: EdgeInsets.only(
              bottom:
                  Gaps.xl + (_whole ? 0 : MediaQuery.paddingOf(context).bottom),
            ),
          ),
        ],
      ),
    );
  }

  Widget _row(BuildContext context, List<MessageView> files, int index) {
    final file = files[index];
    bool handedOver(MessageView file) =>
        file.unproven == UnprovenReason.handedOver;
    final commands = fileCommands(file, people: _member && _whole);
    final row = FileRow(
      key: ValueKey(file.messageId),
      file: file,
      host: this,
      action: _actionOf(file),
      commands: commands,
      onCommand: (command) => unawaited(_onCommand(file, command)),
      onMenu: () => unawaited(_openMenu(file, commands)),
    );
    if (!handedOver(file) || (index > 0 && handedOver(files[index - 1]))) {
      return row;
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        TimelineLine(
          text: CommunitiesLocalizations.of(context).communitiesFilesHandedOver,
        ),
        row,
      ],
    );
  }

  /// In place of the files when there are none.
  Widget _nothing(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    if (widget.view.wait case final wait?) {
      return PagePlaceholder(icon: Icons.hourglass_empty, title: wait.title);
    }
    return switch (_list.older) {
      OlderFiles_Loading() => const PageLoading(),
      OlderFiles_Failed(:final error) => PageError(
        error: error,
        text: describe(context, error),
        onRetry: _list.fetchAgain,
      ),
      OlderFiles_Complete() || null =>
        widget.view.none ??
            PagePlaceholder(
              icon: Icons.folder_open_outlined,
              title: texts.communitiesFilesNone,
              text: _member ? texts.communitiesFilesNoneText : null,
            ),
    };
  }

  /// Whether the list goes back to the first file.
  Widget _older(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return switch (_list.older) {
      OlderFiles_Loading() => TimelineLine(
        text: texts.communitiesFilesOlder,
        busy: true,
      ),
      OlderFiles_Failed() => TimelineLine(
        key: const Key('files.older'),
        text: texts.communitiesFilesOlderFailed,
        icon: Icons.refresh,
        onTap: _list.fetchAgain,
      ),
      OlderFiles_Complete() || null => const SizedBox.shrink(),
    };
  }

  void _openUsage() => unawaited(
    openPage<void>(context, FileUsagePage(communityId: _community.communityId)),
  );

  /// The way to upload, or why there is none.
  Widget _bottom(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    final state = _state;
    final wait = widget.view.wait;
    if (!_member) return ClosedPanel(text: texts.communitiesKeptPanel);
    if (wait != null) return ClosedPanel(text: wait.text);
    if (state == null) {
      return SizedBox(height: MediaQuery.paddingOf(context).bottom);
    }
    if (state.noSend case final reason?) {
      return ClosedPanel(text: _noUploadText(context, reason));
    }
    if (_list.space?.full ?? false) {
      return ClosedPanel(
        text: _manages
            ? texts.communitiesFilesFullAdmin
            : texts.communitiesFilesFull,
        children: [
          if (_manages)
            UsirButton(
              key: const Key('files.usage'),
              label: texts.communitiesFilesUsage,
              rank: ButtonRank.secondary,
              onPressed: _openUsage,
            ),
        ],
      );
    }
    return Material(
      color: UsirColors.of(context).surface,
      child: SafeArea(
        top: false,
        child: ContentWidth(
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: Gaps.l,
              vertical: Gaps.m,
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: Gaps.xs,
              children: [
                ListenableBuilder(
                  listenable: _uploading,
                  builder: (context, _) => UsirButton(
                    key: const Key('files.upload'),
                    label: texts.communitiesFilesUpload,
                    icon: Icons.upload_file,
                    busy: _uploading.running,
                    onPressed: _onUpload,
                  ),
                ),
                if (_largest case final largest?)
                  Text(
                    texts.communitiesFilesUploadLimit(
                      byteSize(context, largest),
                    ),
                    textAlign: TextAlign.center,
                    style: Theme.of(context).textTheme.bodySmall!
                        .copyWith(color: UsirColors.of(context).muted),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  String _noUploadText(BuildContext context, NoSendReason reason) {
    final texts = CommunitiesLocalizations.of(context);
    return switch (reason) {
      NoSendReason_AdminsOnly() => texts.communitiesFilesAdminsOnly,
      NoSendReason_MutedAll() => texts.communitiesFilesMutedAll,
      NoSendReason_Muted(:final untilMs) => texts.communitiesFilesMuted(
        fullTime(context, DateTime.fromMillisecondsSinceEpoch(untilMs)),
      ),
      _ => noSendText(context, reason),
    };
  }
}
