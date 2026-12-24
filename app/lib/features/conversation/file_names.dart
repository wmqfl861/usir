// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../common/common.dart';
import 'l10n/conversation_localizations.dart';
import 'message_texts.dart';

/// The name of a file as somebody else gave it. One that does not fit is cut
/// in the middle: the ending says what the file is, and nobody should have
/// to guess that a program hides behind the name of a picture.
class FileName extends StatelessWidget {
  const FileName({
    super.key,
    required this.name,
    this.maxLines = 2,
    this.style,
  });

  /// The name.
  final String? name;

  /// How many lines it takes at most.
  final int maxLines;

  /// How it looks; like running text by default.
  final TextStyle? style;

  @override
  Widget build(BuildContext context) {
    final name = fileName(context, this.name);
    final style = this.style ?? Theme.of(context).textTheme.bodyLarge;
    return LayoutBuilder(
      builder: (context, constraints) {
        final painter = TextPainter(
          textDirection: Directionality.of(context),
          textScaler: MediaQuery.textScalerOf(context),
          locale: Localizations.maybeLocaleOf(context),
          maxLines: maxLines,
        );
        bool fits(String text) {
          painter
            ..text = TextSpan(
              text: text,
              style: DefaultTextStyle.of(context).style.merge(style),
            )
            ..layout(maxWidth: constraints.maxWidth);
          return !painter.didExceedMaxLines;
        }

        final shown = _longest(name, fits);
        painter.dispose();
        return Text(
          shown,
          semanticsLabel: shown == name ? null : name,
          maxLines: maxLines,
          overflow: TextOverflow.ellipsis,
          style: style,
          textWidthBasis: TextWidthBasis.longestLine,
        );
      },
    );
  }

  /// As much of [name] as [fits].
  static String _longest(String name, bool Function(String text) fits) {
    if (fits(name)) return name;
    var least = _kept + 2;
    var most = name.characters.length - 1;
    while (least < most) {
      final middle = (least + most + 1) ~/ 2;
      if (fits(cutFileName(name, middle))) {
        least = middle;
      } else {
        most = middle - 1;
      }
    }
    return cutFileName(name, least);
  }
}

/// How many characters at the end of a name stay when it is cut.
const _kept = 9;

/// [name] with at most [length] characters, more than ten. It is cut in the
/// middle, so that its ending stays.
String cutFileName(String name, int length) {
  final characters = name.characters;
  if (characters.length <= length) return name;
  final beginning = characters.take(length - _kept - 1);
  return '$beginning…${characters.takeLast(_kept)}';
}

/// The [name] of a file on one line, or words for one without a name.
String fileName(BuildContext context, String? name) {
  final line = _wholeLine(name);
  return line == null
      ? ConversationLocalizations.of(context).conversationFileNameless
      : cutFileName(line, maxFileName);
}

String? _wholeLine(String? name) => nameLine(name, length: 1 << 20);

/// What the file [name] is, going by the name that the user sees and the
/// phone gets.
String _ending(String? name) =>
    (_wholeLine(name) ?? '').split('.').last.toLowerCase();

/// Whether the file [name] is, by its ending, a picture that the core library
/// can read, and so take out of it where and when it was taken
/// ([NewContent.image]).
bool isReadablePicture(String name) =>
    const {'jpg', 'jpeg', 'png', 'webp', 'gif'}.contains(_ending(name));

/// Whether the file [name] is, by its ending, another picture or a video.
/// Phones and cameras write where they were into these too, and the core
/// library cannot take it out.
bool mayTellWhere(String name) => const {
  'heic', 'heif', 'avif', 'tif', 'tiff', //
  'dng', 'raw', 'cr2', 'cr3', 'nef', 'arw', 'orf', 'rw2', 'raf', //
  'mov', 'mp4', 'm4v', '3gp', '3g2',
}.contains(_ending(name));

/// Whether the file [name] installs an app on Android, by its ending. One that
/// came with a message would get in on the trust that the user has in this
/// app, while whoever sent it made it.
bool isInstaller(String? name) =>
    const {'apk', 'apks', 'apkm', 'xapk'}.contains(_ending(name));

/// A picture of what the file [name] is, by its ending: that is what decides
/// how the phone opens it.
IconData fileIcon(String? name) {
  final ending = _ending(name);
  return switch (ending) {
    'pdf' => Icons.picture_as_pdf_outlined,
    'jpg' ||
    'jpeg' ||
    'png' ||
    'gif' ||
    'webp' ||
    'heic' ||
    'bmp' ||
    'svg' ||
    'tif' ||
    'tiff' => Icons.image_outlined,
    'mp4' || 'mov' || 'mkv' || 'avi' || 'webm' || 'm4v' => Icons.movie_outlined,
    'mp3' ||
    'm4a' ||
    'aac' ||
    'wav' ||
    'flac' ||
    'ogg' ||
    'opus' => Icons.audiotrack_outlined,
    'zip' ||
    'rar' ||
    '7z' ||
    'gz' ||
    'tar' ||
    'xz' ||
    'bz2' => Icons.folder_zip_outlined,
    'doc' ||
    'docx' ||
    'odt' ||
    'rtf' ||
    'txt' ||
    'md' ||
    'pages' => Icons.description_outlined,
    'xls' ||
    'xlsx' ||
    'ods' ||
    'csv' ||
    'numbers' => Icons.table_chart_outlined,
    'ppt' || 'pptx' || 'odp' || 'key' => Icons.slideshow_outlined,
    'apk' || 'xapk' || 'aab' => Icons.android,
    _ => Icons.insert_drive_file_outlined,
  };
}
