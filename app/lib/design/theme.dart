// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import 'tokens.dart';

/// The text sizes. Letter spacing is off: Material's widens Chinese text.
const _textTheme = TextTheme(
  // The name of the app on its first page.
  displaySmall: TextStyle(
    fontSize: 40,
    height: 48 / 40,
    fontWeight: FontWeight.w600,
    letterSpacing: 0,
  ),
  // The heading of a page that asks for one thing.
  headlineSmall: TextStyle(
    fontSize: 24,
    height: 32 / 24,
    fontWeight: FontWeight.w600,
    letterSpacing: 0,
  ),
  // The title of a page or dialog.
  titleLarge: TextStyle(
    fontSize: 17,
    height: 24 / 17,
    fontWeight: FontWeight.w600,
    letterSpacing: 0,
  ),
  // The name of something, above other text about it.
  titleMedium: TextStyle(
    fontSize: 16,
    height: 24 / 16,
    fontWeight: FontWeight.w600,
    letterSpacing: 0,
  ),
  titleSmall: TextStyle(
    fontSize: 14,
    height: 20 / 14,
    fontWeight: FontWeight.w600,
    letterSpacing: 0,
  ),
  // Rows, messages and running text.
  bodyLarge: TextStyle(fontSize: 16, height: 24 / 16, letterSpacing: 0),
  // Explanations.
  bodyMedium: TextStyle(fontSize: 14, height: 20 / 14, letterSpacing: 0),
  // Times and other small additions.
  bodySmall: TextStyle(fontSize: 12, height: 16 / 12, letterSpacing: 0),
  // Buttons.
  labelLarge: TextStyle(
    fontSize: 16,
    height: 24 / 16,
    fontWeight: FontWeight.w600,
    letterSpacing: 0,
  ),
  // The tabs and tags.
  labelMedium: TextStyle(
    fontSize: 12,
    height: 16 / 12,
    fontWeight: FontWeight.w500,
    letterSpacing: 0,
  ),
  labelSmall: TextStyle(
    fontSize: 11,
    height: 16 / 11,
    fontWeight: FontWeight.w500,
    letterSpacing: 0,
  ),
);

/// More lines than the texts below a field have with the largest text. With
/// null they would have only one.
const _allLines = 100;

/// The theme of the app for [brightness].
ThemeData usirTheme(Brightness brightness) {
  final colors = switch (brightness) {
    Brightness.light => UsirColors.light,
    Brightness.dark => UsirColors.dark,
  };
  final inverse = switch (brightness) {
    Brightness.light => UsirColors.dark,
    Brightness.dark => UsirColors.light,
  };
  final scheme = ColorScheme(
    brightness: brightness,
    primary: colors.accent,
    onPrimary: colors.onAccent,
    primaryContainer: colors.infoPanel,
    onPrimaryContainer: colors.text,
    secondary: colors.accent,
    onSecondary: colors.onAccent,
    secondaryContainer: colors.infoPanel,
    onSecondaryContainer: colors.text,
    error: colors.danger,
    onError: colors.onDanger,
    errorContainer: colors.dangerPanel,
    onErrorContainer: colors.text,
    surface: colors.surface,
    onSurface: colors.text,
    onSurfaceVariant: colors.muted,
    surfaceDim: colors.page,
    surfaceBright: colors.surface,
    surfaceContainerLowest: colors.surface,
    surfaceContainerLow: colors.surface,
    surfaceContainer: colors.surface,
    surfaceContainerHigh: colors.surface,
    surfaceContainerHighest: colors.page,
    outline: colors.outline,
    outlineVariant: colors.line,
    inverseSurface: inverse.surface,
    onInverseSurface: inverse.text,
    inversePrimary: inverse.accent,
    surfaceTint: Colors.transparent,
  );

  RoundedRectangleBorder rounded(double radius) =>
      RoundedRectangleBorder(borderRadius: BorderRadius.circular(radius));
  OutlineInputBorder fieldBorder(Color color, {double width = 1}) =>
      OutlineInputBorder(
        borderRadius: BorderRadius.circular(Corners.medium),
        borderSide: BorderSide(color: color, width: width),
      );
  const buttonSize = Size(64, minTapHeight);
  const buttonPadding = EdgeInsets.symmetric(
    horizontal: Gaps.l,
    vertical: Gaps.m,
  );

  final base = ThemeData(
    useMaterial3: true,
    brightness: brightness,
    colorScheme: scheme,
    extensions: [colors],
    textTheme: _textTheme,
    scaffoldBackgroundColor: colors.page,
    dividerColor: colors.line,
    splashFactory: InkRipple.splashFactory,
    materialTapTargetSize: MaterialTapTargetSize.padded,
    visualDensity: VisualDensity.standard,
  );
  // With the phone's font, which [_textTheme] does not name.
  final texts = base.textTheme;
  return base.copyWith(
    appBarTheme: AppBarThemeData(
      backgroundColor: colors.page,
      foregroundColor: colors.text,
      elevation: 0,
      scrolledUnderElevation: 0,
      centerTitle: true,
      titleTextStyle: texts.titleLarge,
    ),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: colors.surface,
      modalBackgroundColor: colors.surface,
      showDragHandle: true,
      dragHandleColor: colors.outline,
      constraints: const BoxConstraints(maxWidth: maxContentWidth),
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(
          top: Radius.circular(Corners.sheet),
        ),
      ),
    ),
    cardTheme: CardThemeData(
      color: colors.surface,
      elevation: 0,
      margin: EdgeInsets.zero,
      shape: rounded(Corners.large),
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: colors.surface,
      elevation: 0,
      shape: rounded(Corners.sheet),
      titleTextStyle: texts.titleLarge,
      contentTextStyle: texts.bodyLarge,
    ),
    dividerTheme: DividerThemeData(
      color: colors.line,
      // One pixel of the screen, whatever its density.
      thickness: 0,
      space: 1,
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        minimumSize: buttonSize,
        padding: buttonPadding,
        shape: rounded(Corners.medium),
        textStyle: texts.labelLarge,
      ),
    ),
    inputDecorationTheme: InputDecorationThemeData(
      filled: true,
      fillColor: colors.surface,
      contentPadding: const EdgeInsets.symmetric(
        horizontal: Gaps.l,
        vertical: 14,
      ),
      labelStyle: TextStyle(color: colors.muted),
      floatingLabelStyle: WidgetStateTextStyle.resolveWith(
        (states) => TextStyle(
          color: states.contains(WidgetState.error)
              ? colors.danger
              : states.contains(WidgetState.focused)
              ? colors.accent
              : colors.muted,
        ),
      ),
      hintStyle: TextStyle(color: colors.muted),
      helperStyle: texts.bodyMedium!.copyWith(color: colors.muted),
      errorStyle: texts.bodyMedium!.copyWith(color: colors.danger),
      helperMaxLines: _allLines,
      errorMaxLines: _allLines,
      border: fieldBorder(colors.outline),
      enabledBorder: fieldBorder(colors.outline),
      disabledBorder: fieldBorder(colors.line),
      focusedBorder: fieldBorder(colors.accent, width: 2),
      errorBorder: fieldBorder(colors.danger),
      focusedErrorBorder: fieldBorder(colors.danger, width: 2),
    ),
    navigationBarTheme: NavigationBarThemeData(
      height: 64,
      backgroundColor: colors.surface,
      elevation: 0,
      indicatorColor: Colors.transparent,
      iconTheme: WidgetStateProperty.resolveWith(
        (states) => IconThemeData(
          size: 26,
          color: states.contains(WidgetState.selected)
              ? colors.accent
              : colors.muted,
        ),
      ),
      labelTextStyle: WidgetStateProperty.resolveWith(
        (states) => texts.labelMedium!.copyWith(
          color: states.contains(WidgetState.selected)
              ? colors.accent
              : colors.muted,
        ),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        minimumSize: buttonSize,
        padding: buttonPadding,
        shape: rounded(Corners.medium),
        side: BorderSide(color: colors.outline),
        textStyle: texts.labelLarge,
      ),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      shape: rounded(Corners.medium),
      backgroundColor: inverse.surface,
      contentTextStyle: texts.bodyMedium!.copyWith(color: inverse.text),
      actionTextColor: inverse.accent,
    ),
    textButtonTheme: TextButtonThemeData(
      style: TextButton.styleFrom(
        minimumSize: buttonSize,
        padding: buttonPadding,
        shape: rounded(Corners.medium),
        textStyle: texts.labelLarge,
      ),
    ),
  );
}
