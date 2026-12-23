// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

/// [name] as somebody else chose it, on one line, without what could make it
/// pass for something else: line ends, characters that turn around the text
/// next to them, and characters that nobody can see. Those that emoji are
/// put together with stay. A name of more than [length] characters is cut.
/// Null when nothing is left to read.
///
/// For every name that comes from another phone or server next to the words
/// of the app, such as the name of a device: nobody has checked it.
String? nameLine(String? name, {int length = 64}) {
  final line = (name ?? '')
      .replaceAll(_hidden, '')
      .replaceAll(_spaces, ' ')
      .trim();
  final characters = line.characters;
  if (characters.isEmpty) return null;
  return characters.length <= length ? line : '${characters.take(length - 1)}…';
}

/// Line ends and other controls count as spaces, as do the blanks that are
/// letters or symbols by their class.
final _spaces = RegExp(
  '[\\s\\u0000-\\u001f\\u007f-\\u009f'
  '\\u115f\\u1160\\u2800\\u3164\\uffa0]+',
);

/// The marks and controls of the writing direction, characters without a
/// width, and the invisible letters that tags are made of.
final _hidden = RegExp(
  '[\\u00ad\\u034f\\u061c\\u180e\\u200b\\u200e\\u200f'
  '\\u202a-\\u202e\\u2060-\\u206f\\ufeff\\ufff9-\\ufffb'
  '\\u{e0000}-\\u{e007f}]',
  unicode: true,
);
