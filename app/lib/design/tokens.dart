// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

/// Distances between and inside elements, in logical pixels.
abstract final class Gaps {
  /// Between an icon and its text, or two lines that belong together.
  static const double xs = 4;

  /// Between elements of one group.
  static const double s = 8;

  /// Inside small elements.
  static const double m = 12;

  /// The margin of a page and the padding of a card.
  static const double l = 16;

  /// Between groups.
  static const double xl = 24;

  /// Around the content of a page that asks for one thing.
  static const double xxl = 32;
}

/// Radii of rounded corners.
abstract final class Corners {
  /// Tags and other small elements.
  static const double small = 6;

  /// Buttons, fields and message bubbles.
  static const double medium = 10;

  /// Cards.
  static const double large = 12;

  /// Dialogs and sheets.
  static const double sheet = 16;
}

/// The widest a page's content gets, on tablets and in landscape.
const double maxContentWidth = 640;

/// The lowest height of anything that can be tapped.
const double minTapHeight = 48;

/// The colours of the app, light and dark, with the names of what they are
/// for. The Material colours of [ThemeData.colorScheme] are made from them.
///
/// Every text colour keeps a contrast of 4.5 : 1 with the backgrounds it is
/// used on, and [outline] one of 3 : 1 (WCAG 2.2, level AA);
/// `test/design/tokens_test.dart` holds the pairs.
@immutable
class UsirColors extends ThemeExtension<UsirColors> {
  const UsirColors({
    required this.page,
    required this.surface,
    required this.line,
    required this.outline,
    required this.text,
    required this.muted,
    required this.accent,
    required this.onAccent,
    required this.danger,
    required this.onDanger,
    required this.badge,
    required this.onBadge,
    required this.warning,
    required this.success,
    required this.infoPanel,
    required this.warningPanel,
    required this.dangerPanel,
    required this.ownBubble,
    required this.peerBubble,
  });

  /// The background of a page.
  final Color page;

  /// Cards, bars, dialogs and fields, on the page.
  final Color surface;

  /// The thin line between rows; decoration only, too faint to carry
  /// meaning.
  final Color line;

  /// The edge of a field or a button without a filling.
  final Color outline;

  /// Text.
  final Color text;

  /// Explanations, times, and values next to their name.
  final Color muted;

  /// What can be tapped or is selected.
  final Color accent;

  /// Text and icons on [accent].
  final Color onAccent;

  /// Errors, and actions that cannot be undone.
  final Color danger;

  /// Text and icons on [danger].
  final Color onDanger;

  /// The pill that counts what waits, such as unread messages.
  final Color badge;

  /// The number on [badge].
  final Color onBadge;

  /// Icons and words of a warning.
  final Color warning;

  /// Icons and words that say something went through.
  final Color success;

  /// The panel of a hint.
  final Color infoPanel;

  /// The panel of a warning.
  final Color warningPanel;

  /// The panel of an error.
  final Color dangerPanel;

  /// The bubble of a message this account sent.
  final Color ownBubble;

  /// The bubble of a message of somebody else.
  final Color peerBubble;

  static const light = UsirColors(
    page: Color(0xfff4f5f7),
    surface: Color(0xffffffff),
    line: Color(0xffdcdfe4),
    outline: Color(0xff838892),
    text: Color(0xff1c1c1e),
    muted: Color(0xff5c5f66),
    accent: Color(0xff2459d6),
    onAccent: Color(0xffffffff),
    danger: Color(0xffb3261e),
    onDanger: Color(0xffffffff),
    badge: Color(0xffcf3a32),
    onBadge: Color(0xffffffff),
    warning: Color(0xff8a5300),
    success: Color(0xff1f7a3d),
    infoPanel: Color(0xffe7edfc),
    warningPanel: Color(0xfffdf0d9),
    dangerPanel: Color(0xfffbe8e6),
    ownBubble: Color(0xffd3e0ff),
    peerBubble: Color(0xffffffff),
  );

  static const dark = UsirColors(
    page: Color(0xff131416),
    surface: Color(0xff1d1f22),
    line: Color(0xff34373c),
    outline: Color(0xff7f848d),
    text: Color(0xfff1f2f4),
    muted: Color(0xffa5a9b1),
    accent: Color(0xff7ea2ff),
    onAccent: Color(0xff0c0d0f),
    danger: Color(0xffffb4ab),
    onDanger: Color(0xff690005),
    badge: Color(0xffcf3a32),
    onBadge: Color(0xffffffff),
    warning: Color(0xffffc56e),
    success: Color(0xff7fd49a),
    infoPanel: Color(0xff212b42),
    warningPanel: Color(0xff3a2f1b),
    dangerPanel: Color(0xff43211e),
    ownBubble: Color(0xff24386a),
    peerBubble: Color(0xff1d1f22),
  );

  /// The colours of the theme around [context].
  static UsirColors of(BuildContext context) =>
      Theme.of(context).extension<UsirColors>()!;

  @override
  UsirColors copyWith() => this;

  @override
  UsirColors lerp(UsirColors? other, double t) {
    if (other == null) return this;
    Color mix(Color a, Color b) => Color.lerp(a, b, t)!;
    return UsirColors(
      page: mix(page, other.page),
      surface: mix(surface, other.surface),
      line: mix(line, other.line),
      outline: mix(outline, other.outline),
      text: mix(text, other.text),
      muted: mix(muted, other.muted),
      accent: mix(accent, other.accent),
      onAccent: mix(onAccent, other.onAccent),
      danger: mix(danger, other.danger),
      onDanger: mix(onDanger, other.onDanger),
      badge: mix(badge, other.badge),
      onBadge: mix(onBadge, other.onBadge),
      warning: mix(warning, other.warning),
      success: mix(success, other.success),
      infoPanel: mix(infoPanel, other.infoPanel),
      warningPanel: mix(warningPanel, other.warningPanel),
      dangerPanel: mix(dangerPanel, other.dangerPanel),
      ownBubble: mix(ownBubble, other.ownBubble),
      peerBubble: mix(peerBubble, other.peerBubble),
    );
  }
}

/// What something says, which decides its colour and icon.
enum Tone {
  /// A hint.
  info,

  /// Something to be careful about.
  warning,

  /// An error, or something that cannot be undone.
  danger,

  /// Something went through.
  success;

  /// The colour of the icon and of words in this tone.
  Color ink(UsirColors colors) => switch (this) {
    info => colors.accent,
    warning => colors.warning,
    danger => colors.danger,
    success => colors.success,
  };

  /// The panel behind a text in this tone.
  Color panel(UsirColors colors) => switch (this) {
    info || success => colors.infoPanel,
    warning => colors.warningPanel,
    danger => colors.dangerPanel,
  };

  /// The icon beside a text in this tone.
  IconData get icon => switch (this) {
    info => Icons.info_outline,
    warning => Icons.warning_amber_rounded,
    danger => Icons.error_outline,
    success => Icons.check_circle_outline,
  };
}
