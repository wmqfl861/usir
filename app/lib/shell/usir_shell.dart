// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../design/design.dart';
import '../features/common/common.dart';
import '../features/communities/l10n/communities_localizations.dart';
import '../features/conversation/l10n/conversation_localizations.dart';
import '../features/me/l10n/me_localizations.dart';
import '../features/messages/l10n/messages_localizations.dart';
import 'core_scope.dart';
import 'home_tabs.dart';
import 'languages.dart';

/// The app: its pages on the core library [core]. It tells the core library
/// when the app goes to the background and back.
class UsirShell extends StatefulWidget {
  const UsirShell({
    super.key,
    required this.core,
    this.locale,
    this.themeMode = ThemeMode.system,
    this.home = const HomeTabs(),
  });

  /// The core library, real or mock.
  final UsirApp core;

  /// The language; by default the one of the phone, see [chooseLocale].
  final Locale? locale;

  /// Light or dark; by default as the phone is set.
  final ThemeMode themeMode;

  /// The first page. Tests start with the page they are about.
  final Widget home;

  @override
  State<UsirShell> createState() => _UsirShellState();
}

class _UsirShellState extends State<UsirShell> {
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(
      onStateChange: (state) => widget.core.setForeground(
        foreground: state == AppLifecycleState.resumed,
      ),
    );
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CoreScope(
    core: widget.core,
    child: UsirFrame(
      locale: widget.locale,
      themeMode: widget.themeMode,
      home: widget.home,
    ),
  );
}

/// What every page needs around it besides the core library: the theme, the
/// texts and the navigator.
class UsirFrame extends StatelessWidget {
  const UsirFrame({
    super.key,
    this.locale,
    this.themeMode = ThemeMode.system,
    required this.home,
  });

  /// The language; by default the one of the phone, see [chooseLocale].
  final Locale? locale;

  /// Light or dark; by default as the phone is set.
  final ThemeMode themeMode;

  /// The first page.
  final Widget home;

  /// The texts of every feature: a new directory under `features/` adds its
  /// class here.
  static const localizationsDelegates = [
    ...GlobalMaterialLocalizations.delegates,
    CommonLocalizations.delegate,
    MessagesLocalizations.delegate,
    CommunitiesLocalizations.delegate,
    ConversationLocalizations.delegate,
    MeLocalizations.delegate,
  ];

  static final _light = usirTheme(Brightness.light);
  static final _dark = usirTheme(Brightness.dark);

  @override
  Widget build(BuildContext context) => MaterialApp(
    onGenerateTitle: (context) => CommonLocalizations.of(context).commonAppName,
    theme: _light,
    darkTheme: _dark,
    themeMode: themeMode,
    locale: locale,
    supportedLocales: supportedLocales,
    localeListResolutionCallback: (preferred, _) => chooseLocale(preferred),
    localizationsDelegates: localizationsDelegates,
    home: home,
  );
}
