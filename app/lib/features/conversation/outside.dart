// SPDX-License-Identifier: AGPL-3.0-only

import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/system_services.dart';
import '../common/common.dart';
import 'attachments.dart';
import 'file_names.dart';
import 'l10n/conversation_localizations.dart';

// What came with a message, on its way out of the app: into another app, to
// where the user keeps files, or into their photos. Each writes a copy of it
// first, which nobody else can read before the user has said where it goes,
// and deletes what is left of it. They fail with a [UsirError].

/// Whether the file of [message] is on this phone, so that it can leave the
/// app. One that the user is sending is still where they took it from.
bool isKeptHere(MessageView message) =>
    attachmentOf(message.content)?.state is AttachmentState_Local;

/// Whether the user can open the file of [message] in another app now.
bool mayOpen(MessageView message) => switch (message.content) {
  MessageContent_File(:final file) =>
    isKeptHere(message) && !isInstaller(file.name),
  _ => false,
};

/// Opens the file of [message] in the app that the user has for files of its
/// kind. Where there is none they can keep the file instead.
Future<void> openOutside(
  BuildContext context,
  Conversation conversation,
  MessageView message,
) {
  final system = SystemScope.of(context);
  final name = fileName(context, attachmentOf(message.content)?.name);
  return _withCopy(system, conversation, message, (path) async {
    // While a large file was written, the user may have gone elsewhere.
    if (!_isHere(context)) return;
    if (await system.openFile(path, name: name) || !context.mounted) return;
    final texts = ConversationLocalizations.of(context);
    final keeps = await confirm(
      context,
      title: texts.conversationOpensNowhere,
      text: texts.conversationOpensNowhereText,
      confirmLabel: texts.conversationSave,
    );
    if (keeps && context.mounted) await _keep(context, system, path, name);
  });
}

/// Lets the user keep a copy of the file of [message] outside of the app.
Future<void> keepOutside(
  BuildContext context,
  Conversation conversation,
  MessageView message,
) {
  final system = SystemScope.of(context);
  final name = fileName(context, attachmentOf(message.content)?.name);
  return _withCopy(system, conversation, message, (path) async {
    if (_isHere(context)) await _keep(context, system, path, name);
  });
}

/// Adds the picture of [message] to the photos of the user, who lets the app
/// do that or not.
Future<void> addToPhotos(
  BuildContext context,
  Conversation conversation,
  MessageView message,
) {
  final system = SystemScope.of(context);
  final texts = ConversationLocalizations.of(context);
  // One from somebody's photos comes without its name.
  final name = switch (attachmentOf(message.content)?.name) {
    null => texts.conversationPhotoName(
      DateFormat(
        'yyyy-MM-dd HH.mm.ss',
        'en',
      ).format(DateTime.fromMillisecondsSinceEpoch(message.sentAtMs)),
    ),
    final name => fileName(context, name),
  };
  return _withCopy(system, conversation, message, (path) async {
    if (!_isHere(context)) return;
    final bool added;
    try {
      added = await system.savePicture(path, name: name);
    } on UsirError catch (error) {
      if (error.code != SystemErrorCodes.fileUnreadable) rethrow;
      if (!context.mounted) return;
      return tell(
        context,
        title: texts.conversationNotInPhotos,
        text: texts.conversationPhotoUnknown,
      );
    }
    if (!context.mounted) return;
    if (added) return toast(context, texts.conversationInPhotos);
    final common = CommonLocalizations.of(context);
    final goes = await confirm(
      context,
      title: texts.conversationNotInPhotos,
      text: texts.conversationPhotosClosed,
      confirmLabel: common.commonOpenSettings,
    );
    if (goes && !await system.openAppSettings() && context.mounted) {
      toast(context, common.commonNoSettings);
    }
  });
}

Future<void> _keep(
  BuildContext context,
  SystemServices system,
  String path,
  String name,
) async {
  final saved = ConversationLocalizations.of(context).conversationSaved;
  if (await system.keepFile(path, name: name) && context.mounted) {
    toast(context, saved);
  }
}

/// Whether the user is still on the page around [context].
bool _isHere(BuildContext context) =>
    context.mounted && (ModalRoute.isCurrentOf(context) ?? true);

Future<void> _withCopy(
  SystemServices system,
  Conversation conversation,
  MessageView message,
  Future<void> Function(String path) use,
) async {
  final path = await system.newFile();
  try {
    await conversation.exportAttachment(
      messageId: message.messageId,
      path: path,
    );
    await use(path);
  } finally {
    await system.deleteFile(path);
  }
}
