// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../conversation/attachments.dart';
import '../conversation/conversation_host.dart';
import '../conversation/file_names.dart';
import '../conversation/l10n/conversation_localizations.dart';
import '../conversation/message_files.dart';
import '../conversation/message_menu.dart';
import '../conversation/message_texts.dart';
import '../conversation/outside.dart';
import '../reports/l10n/reports_localizations.dart';
import 'community_texts.dart';
import 'l10n/communities_localizations.dart';

/// What the user can do with a group file.
enum FileCommand {
  /// See an image.
  look,

  /// Bring it to this phone.
  download,

  /// Stop bringing it.
  stopDownload,

  /// Open it in another app.
  open,

  /// Keep a copy outside of the app.
  save,

  /// Send it on to a private chat or a channel.
  forward,

  /// Upload it once more, which failed.
  uploadAgain,

  /// Take it back while it is being uploaded.
  stopUpload,

  /// Take it off the list after the upload failed.
  forgetUpload,

  /// See why the operator of the community's server deleted it.
  why,

  /// See who uploaded it.
  person,

  /// Report it to the owner and admins.
  report,

  /// Delete it for everyone.
  delete,

  /// Try that once more, which the server has refused.
  deleteAgain;

  /// What it is called.
  String label(BuildContext context, MessageView file) {
    final texts = CommunitiesLocalizations.of(context);
    final shared = ConversationLocalizations.of(context);
    return switch (this) {
      look => texts.communitiesFilesLook,
      download => shared.conversationDownload,
      stopDownload => shared.conversationStopDownload,
      open => shared.conversationOpen,
      save => shared.conversationSave,
      forward => shared.conversationForward,
      uploadAgain =>
        file.sending?.sendLabel(context) ??
            CommonLocalizations.of(context).commonRetry,
      stopUpload => texts.communitiesFilesStopUpload,
      forgetUpload => texts.communitiesFilesForget,
      why => texts.communitiesFilesWhy,
      person => shared.conversationOpenMember(
        memberName(context, file.sender?.name),
      ),
      report => ReportsLocalizations.of(context).reportsReport,
      delete => shared.conversationDelete,
      deleteAgain => texts.communitiesFilesDeleteAgain,
    };
  }

  /// A picture of it.
  IconData get icon => switch (this) {
    look => Icons.image_outlined,
    download => Icons.download,
    stopDownload || stopUpload => Icons.close,
    open => Icons.open_in_new,
    save => Icons.save_outlined,
    forward => Icons.shortcut,
    uploadAgain || deleteAgain => Icons.refresh,
    forgetUpload => Icons.playlist_remove,
    why => Icons.help_outline,
    person => Icons.person_outline,
    report => Icons.flag_outlined,
    delete => Icons.delete_outline,
  };

  /// Whether it is the next thing to do with a file, which has a button of
  /// its own beside it.
  bool get isNext => switch (this) {
    download ||
    stopDownload ||
    open ||
    save ||
    uploadAgain ||
    stopUpload ||
    deleteAgain => true,
    look ||
    forward ||
    forgetUpload ||
    why ||
    person ||
    report ||
    delete => false,
  };
}

/// What shows in place of the name when the app cannot tell what the file of
/// [content] is.
String? hiddenFileText(BuildContext context, MessageContent content) {
  final texts = CommunitiesLocalizations.of(context);
  return switch (content) {
    MessageContent_Unreadable(:final reason) => switch (reason) {
      UnreadableReason.keyMissing => texts.communitiesFilesKeyMissing,
      UnreadableReason.notThereYet => texts.communitiesFilesNotThereYet,
      UnreadableReason.damaged => texts.communitiesFilesDamaged,
    },
    MessageContent_Unvouched(:final reason) => switch (reason) {
      UnvouchedReason.notEncrypted => texts.communitiesFilesNotEncrypted,
      UnvouchedReason.unknownDevice => texts.communitiesFilesUnknownDevice,
    },
    MessageContent_Recalled() => texts.communitiesFilesDeletedOwn,
    _ => null,
  };
}

/// What the user can do with [file] now, the next thing first. It comes from
/// [source] where it is not here yet. [people] says whether they can see who
/// uploaded it.
List<FileCommand> fileCommands(
  MessageView file, {
  required ContentSource source,
  required bool people,
}) {
  final state = switch (attachmentOf(file.content)) {
    null => null,
    final attachment => stateOf(file, attachment, source),
  };
  final can = file.actions.contains;
  final stays = file.sending is SendState_NotRecalled;
  if (file.content is MessageContent_Recalled) return const [FileCommand.why];
  switch (file.sending) {
    case SendState_Sending() ||
        SendState_Waiting() ||
        SendState_AsksForServer():
      return [if (can(MessageAction.recall)) FileCommand.stopUpload];
    case final SendState_Failed failed:
      return [
        if (can(MessageAction.sendNow)) FileCommand.uploadAgain,
        if (can(MessageAction.recall))
          // Others may have it: that is more than to forget an upload.
          failed.mayBeSent ? FileCommand.delete : FileCommand.forgetUpload,
      ];
    case SendState_Sent() ||
        SendState_Delivered() ||
        SendState_NotReceived() ||
        SendState_NotRecalled() ||
        null:
  }
  return [
    if (stays && can(MessageAction.recall)) FileCommand.deleteAgain,
    ...switch (state) {
      AttachmentState_Remote() ||
      AttachmentState_Failed() => const [FileCommand.download],
      AttachmentState_Transferring() ||
      AttachmentState_Paused() => const [FileCommand.stopDownload],
      AttachmentState_Local() => [
        if (mayOpen(file)) FileCommand.open,
        FileCommand.save,
      ],
      AttachmentState_Gone() || null => const <FileCommand>[],
    },
    if (file.content is MessageContent_Image && state is! AttachmentState_Gone)
      FileCommand.look,
    if (mayForward(file)) FileCommand.forward,
    if (file.outgoing && file.deletedByOperator) FileCommand.why,
    // Nobody knows who sent what nobody vouches for.
    if (people &&
        !file.outgoing &&
        file.sender != null &&
        file.content is! MessageContent_Unvouched)
      FileCommand.person,
    if (can(MessageAction.report)) FileCommand.report,
    if (!stays && can(MessageAction.recall) || can(MessageAction.delete))
      FileCommand.delete,
  ];
}

/// A group file in the list: what it is called, who uploaded it and when, how
/// far it is, and a button for the next thing to do with it.
class FileRow extends StatelessWidget {
  const FileRow({
    super.key,
    required this.file,
    required this.host,
    required this.action,
    required this.commands,
    required this.onCommand,
    required this.onMenu,
  });

  /// The message that brought it.
  final MessageView file;

  /// The page around it.
  final FileHost host;

  /// What the user is doing with it now, and why that did not work.
  final UserAction action;

  /// What they can do with it.
  final List<FileCommand> commands;

  /// Does one of [commands].
  final ValueChanged<FileCommand> onCommand;

  /// Shows all of them.
  final VoidCallback onMenu;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: action,
    builder: (context, _) {
      final next = commands.where((command) => command.isNext).firstOrNull;
      return Material(
        color: UsirColors.of(context).surface,
        child: Row(
          children: [
            Expanded(child: _about(context)),
            if (action.running)
              const SizedBox.square(
                dimension: minTapHeight,
                child: Center(
                  child: SizedBox.square(
                    dimension: 20,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  ),
                ),
              )
            else if (next != null)
              IconButton(
                key: Key('file.${next.name}'),
                tooltip: next.label(context, file),
                icon: Icon(next.icon),
                onPressed: () => onCommand(next),
              ),
            const SizedBox(width: Gaps.xs),
          ],
        ),
      );
    },
  );

  Widget _about(BuildContext context) {
    final attachment = attachmentOf(file.content);
    final hidden = hiddenFileText(context, file.content);
    // One thing after the other.
    final menu = commands.isEmpty || action.running ? null : onMenu;
    return MergeSemantics(
      child: Semantics(
        button: menu != null,
        child: InkWell(
          key: Key('file.${file.messageId}'),
          onTap: menu,
          child: Padding(
            padding: const EdgeInsetsDirectional.fromSTEB(
              Gaps.l,
              10,
              Gaps.xs,
              10,
            ),
            child: Row(
              spacing: Gaps.m,
              children: [
                RowIcon(
                  icon: switch (file.content) {
                    MessageContent_Voice() => Icons.mic_none,
                    MessageContent_Recalled() => Icons.delete_outline,
                    _ when hidden != null => Icons.no_encryption_outlined,
                    _ => fileIcon(attachment?.name),
                  },
                  tone: hidden == null ? Tone.info : Tone.warning,
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: 2,
                    children: [
                      if (hidden == null)
                        FileName(name: attachment?.name)
                      else
                        Text(hidden),
                      Text(
                        _line(context, attachment?.size),
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: _small(context),
                      ),
                      ?_state(context, attachment),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// How large it is, when it came and from whom. The name comes last: it is
  /// what can be long.
  String _line(BuildContext context, BigInt? size) => [
    if (size != null) byteSize(context, size.toInt()),
    listTime(context, DateTime.fromMillisecondsSinceEpoch(file.sentAtMs)),
    if (file.content is! MessageContent_Unvouched)
      file.outgoing
          ? ConversationLocalizations.of(context).conversationMe
          : memberName(context, file.sender?.name),
  ].join(' · ');

  TextStyle _small(BuildContext context, [Tone? tone]) {
    final colors = UsirColors.of(context);
    return Theme.of(context).textTheme.bodySmall!
        .copyWith(color: tone?.ink(colors) ?? colors.muted);
  }

  /// How far it is on its way, or what is wrong with it.
  Widget? _state(BuildContext context, AttachmentInfo? attachment) {
    final texts = ConversationLocalizations.of(context);
    Widget text(String text, [Tone? tone]) =>
        Text(text, style: _small(context, tone));
    if (action.error case final error?) {
      return Semantics(
        liveRegion: true,
        child: text(host.describe(context, error), Tone.danger),
      );
    }
    final sending = file.sending;
    final why = switch (sending) {
      SendState_NotRecalled(:final error) => CommunitiesLocalizations.of(
        context,
      ).communitiesFilesNotDeleted(host.describe(context, error)),
      _ => sending?.explanation(context, host.describe, hasFile: true),
    };
    if (why != null) return text(why, sending?.tone);
    final state = attachment == null
        ? null
        : stateOf(file, attachment, host.source);
    return switch (state) {
      AttachmentState_Transferring() => TransferValue(
        conversation: host.conversation,
        messageId: file.messageId,
        builder: (context, progress) =>
            TransferLine(progress: progress, style: _small(context)),
      ),
      AttachmentState_Paused() => text(host.whyPaused(context)),
      AttachmentState_Failed(:final error) => text(
        '${texts.conversationDownloadFailed}\n'
        '${host.describe(context, error)}',
        Tone.danger,
      ),
      _ when file.deletedByOperator => text(
        CommunitiesLocalizations.of(context).communitiesFilesDeletedByOperator,
      ),
      AttachmentState_Gone() => text(
        goneText(context, file.content, host.source),
      ),
      _ when file.unproven == UnprovenReason.oldBackup => text(
        CommunitiesLocalizations.of(context).communitiesFilesOldBackup,
      ),
      _ => null,
    };
  }
}
