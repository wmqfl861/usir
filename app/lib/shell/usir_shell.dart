// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../design/design.dart';
import '../features/account/l10n/account_localizations.dart';
import '../features/backup/l10n/backup_localizations.dart';
import '../features/common/common.dart';
import '../features/communities/l10n/communities_localizations.dart';
import '../features/community_admin/l10n/community_admin_localizations.dart';
import '../features/conversation/l10n/conversation_localizations.dart';
import '../features/directory/l10n/directory_localizations.dart';
import '../features/keys/l10n/keys_localizations.dart';
import '../features/me/l10n/me_localizations.dart';
import '../features/measure/l10n/measure_localizations.dart';
import '../features/messages/l10n/messages_localizations.dart';
import '../features/moving/l10n/moving_localizations.dart';
import '../features/pictures/l10n/pictures_localizations.dart';
import '../features/recovery/l10n/recovery_localizations.dart';
import '../features/reports/l10n/reports_localizations.dart';
import '../features/scan/l10n/scan_localizations.dart';
import '../features/security/l10n/security_localizations.dart';
import '../features/updates/l10n/updates_localizations.dart';
import '../features/updates/update_first.dart';
import '../platform/push.dart';
import '../platform/updates.dart';
import 'all_sent.dart';
import 'app_lock.dart';
import 'connection_watch.dart';
import 'core_scope.dart';
import 'core_values.dart';
import 'languages.dart';
import 'new_phone_strip.dart';
import 'opened_links.dart';
import 'phone_notices.dart';
import 'session_gate.dart';
import 'system_services.dart';
import 'updates_scope.dart';

/// The app: its pages on the core library [core] and the phone [system]. It
/// tells the core library when the app goes to the background and back, and
/// which links open it, and goes to the conversation of a notice that the user
/// taps.
class UsirShell extends StatefulWidget {
  const UsirShell({
    super.key,
    required this.core,
    this.system = const NoSystemServices(),
    this.push,
    this.updates,
    this.locale,
    this.themeMode = ThemeMode.system,
    this.home = const SessionGate(),
  });

  /// The core library, real or mock.
  final UsirApp core;

  /// What the phone does for the pages.
  final SystemServices system;

  /// What the phone does so that the user hears of new messages while the app
  /// is closed; without it the app does not speak of that.
  final PhonePush? push;

  /// The updates of the app itself; null in an app that a store updates, and
  /// until they are there.
  final AppUpdates? updates;

  /// The language; by default the one that the user chose in the settings,
  /// or else the one of the phone, see [chooseLocale].
  final Locale? locale;

  /// Light or dark; by default as the phone is set.
  final ThemeMode themeMode;

  /// The first page. Tests start with the page they are about.
  final Widget home;

  @override
  State<UsirShell> createState() => _UsirShellState();
}

class _UsirShellState extends State<UsirShell> {
  final _navigator = GlobalKey<NavigatorState>();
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
    child: SystemScope(
      system: widget.system,
      child: UpdatesScope(
        updates: widget.updates,
        child: PhoneNotices(
          push: widget.push,
          child: OpenedLinks(
            child: ConnectionWatch(
              child: CoreValue(
                stream: (core) => core.settings().settings(),
                builder: (context, settings) => AppLock(
                  isOn: settings?.appLock,
                  child: UsirFrame(
                    locale: widget.locale ?? localeOf(settings?.language),
                    themeMode: widget.themeMode,
                    navigator: _navigator,
                    builder: (context, child) => AppLockCover(
                      child: AllSent(
                        child: NewPhoneStrip(
                          navigator: _navigator,
                          child: child!,
                        ),
                      ),
                    ),
                    home: UpdateFirst(child: widget.home),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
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
    this.navigator,
    this.builder,
    required this.home,
  });

  /// The language; by default the one of the phone, see [chooseLocale].
  final Locale? locale;

  /// Light or dark; by default as the phone is set.
  final ThemeMode themeMode;

  /// The key of the navigator, for what is around it and opens pages.
  final GlobalKey<NavigatorState>? navigator;

  /// Puts something around the navigator with all pages and dialogs.
  final TransitionBuilder? builder;

  /// The first page.
  final Widget home;

  /// The texts of every feature: a new directory under `features/` adds its
  /// class here.
  static const localizationsDelegates = [
    ...GlobalMaterialLocalizations.delegates,
    CommonLocalizations.delegate,
    AccountLocalizations.delegate,
    KeysLocalizations.delegate,
    BackupLocalizations.delegate,
    RecoveryLocalizations.delegate,
    MessagesLocalizations.delegate,
    CommunitiesLocalizations.delegate,
    CommunityAdminLocalizations.delegate,
    DirectoryLocalizations.delegate,
    ReportsLocalizations.delegate,
    ConversationLocalizations.delegate,
    MeLocalizations.delegate,
    ScanLocalizations.delegate,
    MeasureLocalizations.delegate,
    SecurityLocalizations.delegate,
    MovingLocalizations.delegate,
    PicturesLocalizations.delegate,
    UpdatesLocalizations.delegate,
  ];

  /// The themes, each made once. A phone needs one platform; the tests go
  /// through several.
  static final _themes = <(TargetPlatform, Brightness), ThemeData>{};

  static ThemeData _theme(Brightness brightness) =>
      _themes[(defaultTargetPlatform, brightness)] ??= usirTheme(brightness);

  @override
  Widget build(BuildContext context) => MaterialApp(
    navigatorKey: navigator,
    onGenerateTitle: (context) => CommonLocalizations.of(context).commonAppName,
    theme: _theme(Brightness.light),
    darkTheme: _theme(Brightness.dark),
    themeMode: themeMode,
    locale: locale,
    supportedLocales: supportedLocales,
    localeListResolutionCallback: (preferred, _) => chooseLocale(preferred),
    localizationsDelegates: localizationsDelegates,
    builder: (context, child) => SystemBars(
      child: TextSizes(child: builder?.call(context, child) ?? child!),
    ),
    home: home,
  );
}
