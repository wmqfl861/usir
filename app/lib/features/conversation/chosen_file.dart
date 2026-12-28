// SPDX-License-Identifier: AGPL-3.0-only

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/system_services.dart';
import 'file_names.dart';
import 'message_texts.dart';

/// Lets the user choose a file of at most [limit] bytes in the dialog of the
/// phone, and gives it to [send]. A picture goes without the place where it
/// was taken, as long as the core library can take that out.
///
/// [agrees] is asked before the file goes: `asItIs` when it is a photo or a
/// video that may say where it was taken, and nobody can take that out. A
/// file that is not what its name says is asked about twice.
///
/// True once [send] has taken the file; false when the user closed the
/// dialog or did not agree. Fails with `USIR_MEDIA_TOO_LARGE` for a file that
/// is too large, as the server would, and else with what the phone and [send]
/// fail with. Of what was not sent no copy is left.
Future<bool> sendChosenFile({
  required SystemServices system,
  required int? limit,
  required Future<bool> Function(String name, {required bool asItIs}) agrees,
  required Future<void> Function(NewContent content) send,
}) async {
  final copy = await system.newFile();
  var sent = false;
  try {
    final name = await system.pickFile(to: copy, limit: limit);
    if (name != null) sent = await _send(copy, name, agrees, send);
    return sent;
  } on UsirError catch (error) {
    if (error.code != SystemErrorCodes.fileTooLarge) rethrow;
    throw tooLargeToSend(limit);
  } finally {
    // From then on it is the core library's.
    if (!sent) await system.deleteFile(copy);
  }
}

/// What sending a file fails with that has more than [limit] bytes, as it
/// would when the server says so.
UsirError tooLargeToSend(int? limit) => UsirError(
  kind: ErrorKind.invalidInput,
  code: UsirErrorCodes.mediaTooLarge,
  message: 'the file is larger than what can be sent',
  params: ErrorParams(maxBytes: limit),
);

Future<bool> _send(
  String copy,
  String name,
  Future<bool> Function(String name, {required bool asItIs}) agrees,
  Future<void> Function(NewContent content) send,
) async {
  if (isReadablePicture(name)) {
    if (!await agrees(name, asItIs: false)) return false;
    try {
      await send(NewContent.image(path: copy, original: true, name: name));
      return true;
    } on UsirError catch (error) {
      final isOther = error.kind == ErrorKind.invalidInput;
      if (!isOther || error.code == fileEmpty) rethrow;
      // It is not what its name says.
    }
    if (!await agrees(name, asItIs: true)) return false;
  } else if (!await agrees(name, asItIs: mayTellWhere(name))) {
    return false;
  }
  await send(NewContent.file(path: copy, name: name));
  return true;
}
