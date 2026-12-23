// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

/// Whose picture an [Avatar] is.
enum AvatarKind {
  /// A person: round.
  person,

  /// A community: a square with round corners.
  community;

  /// The corners of a picture that is [size] wide and high.
  BorderRadius corners(double size) => BorderRadius.circular(switch (this) {
    person => size / 2,
    community => size / 5,
  });
}

/// The picture of a person or a community. Without one, or until it is
/// there, it shows the first letter of the name on a colour that belongs to
/// the [id], so that two of the same name do not look the same.
///
/// Screen readers skip it: the name stands next to it.
class Avatar extends StatelessWidget {
  const Avatar({
    super.key,
    required this.id,
    this.name,
    this.image,
    this.kind = AvatarKind.person,
    this.size = 44,
  });

  /// The account or community, which decides the colour.
  final String id;

  /// The name, for the letter.
  final String? name;

  /// The picture, from the core library's files.
  final ImageProvider? image;

  /// Whose it is.
  final AvatarKind kind;

  /// Its width and height.
  final double size;

  /// The colours behind the letters; white keeps a contrast of 4.5 : 1 on
  /// each of them.
  static const inks = [
    Color(0xff2f6f8f),
    Color(0xff7a4fa3),
    Color(0xffa3483f),
    Color(0xff36753f),
    Color(0xff8a5a1c),
    Color(0xff4a5fb0),
    Color(0xff9c3f74),
    Color(0xff4f6670),
  ];

  /// The colour that belongs to [id]: FNV-1a, which stays the same on every
  /// phone and in every version of Dart, unlike [String.hashCode].
  static Color inkOf(String id) {
    var hash = 0x811c9dc5;
    for (final unit in id.codeUnits) {
      hash = ((hash ^ unit) * 0x01000193) & 0xffffffff;
    }
    return inks[hash % inks.length];
  }

  @override
  Widget build(BuildContext context) {
    final letter = switch (name?.trim()) {
      null || '' => null,
      final name => name.characters.first.toUpperCase(),
    };
    final without = ColoredBox(
      color: inkOf(id),
      child: Center(
        child: letter == null
            ? Icon(
                switch (kind) {
                  AvatarKind.person => Icons.person,
                  AvatarKind.community => Icons.groups,
                },
                size: size * 0.6,
                color: Colors.white,
              )
            : Text(
                letter,
                // The size of the picture, not of the text.
                textScaler: TextScaler.noScaling,
                style: TextStyle(
                  fontSize: size * 0.45,
                  height: 1,
                  color: Colors.white,
                ),
              ),
      ),
    );
    return ExcludeSemantics(
      child: SizedBox.square(
        dimension: size,
        child: ClipRRect(
          borderRadius: kind.corners(size),
          child: switch (image) {
            null => without,
            final image => Image(
              image: image,
              fit: BoxFit.cover,
              frameBuilder: (context, picture, frame, _) =>
                  frame == null ? without : picture,
              errorBuilder: (context, _, _) => without,
            ),
          },
        ),
      ),
    );
  }
}
