// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'directory_localizations_en.dart';
import 'directory_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of DirectoryLocalizations
/// returned by `DirectoryLocalizations.of(context)`.
///
/// Applications need to include `DirectoryLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/directory_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: DirectoryLocalizations.localizationsDelegates,
///   supportedLocales: DirectoryLocalizations.supportedLocales,
///   home: MyApplicationHome(),
/// );
/// ```
///
/// ## Update pubspec.yaml
///
/// Please make sure to update your pubspec.yaml to include the following
/// packages:
///
/// ```yaml
/// dependencies:
///   # Internationalization support.
///   flutter_localizations:
///     sdk: flutter
///   intl: any # Use the pinned version from flutter_localizations
///
///   # Rest of dependencies
/// ```
///
/// ## iOS Applications
///
/// iOS applications define key application metadata, including supported
/// locales, in an Info.plist file that is built into the application bundle.
/// To configure the locales supported by your app, you’ll need to edit this
/// file.
///
/// First, open your project’s ios/Runner.xcworkspace Xcode workspace file.
/// Then, in the Project Navigator, open the Info.plist file under the Runner
/// project’s Runner folder.
///
/// Next, select the Information Property List item, select Add Item from the
/// Editor menu, then select Localizations from the pop-up menu.
///
/// Select and expand the newly-created Localizations item then, for each
/// locale your application supports, add a new item and select the locale
/// you wish to add from the pop-up menu in the Value field. This list should
/// be consistent with the languages listed in the DirectoryLocalizations.supportedLocales
/// property.
abstract class DirectoryLocalizations {
  DirectoryLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static DirectoryLocalizations of(BuildContext context) {
    return Localizations.of<DirectoryLocalizations>(
      context,
      DirectoryLocalizations,
    )!;
  }

  static const LocalizationsDelegate<DirectoryLocalizations> delegate =
      _DirectoryLocalizationsDelegate();

  /// A list of this localizations delegate along with the default localizations
  /// delegates.
  ///
  /// Returns a list of localizations delegates containing this delegate along with
  /// GlobalMaterialLocalizations.delegates.
  ///
  /// Additional delegates can be added by appending to this list in
  /// MaterialApp. This list does not have to be used at all if a custom list
  /// of delegates is preferred or required.
  static const List<LocalizationsDelegate<dynamic>> localizationsDelegates =
      <LocalizationsDelegate<dynamic>>[
        delegate,
        ...GlobalMaterialLocalizations.delegates,
      ];

  /// A list of this localizations delegate's supported locales.
  static const List<Locale> supportedLocales = <Locale>[
    Locale('en'),
    Locale('zh'),
  ];

  /// Title of the page that searches the public directory of communities.
  ///
  /// In zh, this message translates to:
  /// **'公开的社群'**
  String get directoryTitle;

  /// On what looks like a search field at the top of the Communities page. Tapping it opens the page that searches.
  ///
  /// In zh, this message translates to:
  /// **'搜索公开的社群，或者粘贴链接'**
  String get directoryEntry;

  /// Hint in the search field on the page of the public communities.
  ///
  /// In zh, this message translates to:
  /// **'关键词，或者社群的链接'**
  String get directoryField;

  /// Tooltip of the button that empties the search field.
  ///
  /// In zh, this message translates to:
  /// **'清空'**
  String get directoryClear;

  /// Row that searches the public communities for what the user typed.
  ///
  /// In zh, this message translates to:
  /// **'搜索“{text}”'**
  String directorySearchFor(String text);

  /// Shown instead of directorySearchFor when the user typed more than the directory takes.
  ///
  /// In zh, this message translates to:
  /// **'太长了，最多 100 个字。'**
  String get directoryTooLong;

  /// Row that opens the link that the user pasted into the search field.
  ///
  /// In zh, this message translates to:
  /// **'打开这个链接'**
  String get directoryOpenLink;

  /// Below directoryOpenLink.
  ///
  /// In zh, this message translates to:
  /// **'链接不会发给社群目录。'**
  String get directoryLinkStays;

  /// The first of the interests on the page of the public communities: every one of them.
  ///
  /// In zh, this message translates to:
  /// **'全部'**
  String get directoryAll;

  /// On the page of the public communities: only those with this tag are shown.
  ///
  /// In zh, this message translates to:
  /// **'标签：{tag}'**
  String directoryTag(String tag);

  /// Tooltip of the button that removes directoryTag.
  ///
  /// In zh, this message translates to:
  /// **'不再按这个标签找'**
  String get directoryTagOff;

  /// On a public community that the user is in.
  ///
  /// In zh, this message translates to:
  /// **'已加入'**
  String get directoryJoined;

  /// Title when no public community fits what the user looks for.
  ///
  /// In zh, this message translates to:
  /// **'没有找到'**
  String get directoryNone;

  /// Below directoryNone.
  ///
  /// In zh, this message translates to:
  /// **'换个词或者换个兴趣试试。没有公开的社群搜不到，要用它的链接或者二维码打开。'**
  String get directoryNoneText;

  /// When the search has seen many communities that this server does not show, and waits for the user to go on.
  ///
  /// In zh, this message translates to:
  /// **'还没有找完'**
  String get directoryNotFinished;

  /// Button that goes on with the search after directoryNotFinished.
  ///
  /// In zh, this message translates to:
  /// **'继续找'**
  String get directoryGoOn;

  /// Error when the public communities are searched. The server answers the same when the directory is out of reach and when it has none. The link goes into the search field at the top of the page.
  ///
  /// In zh, this message translates to:
  /// **'现在用不了社群目录。可能是暂时连不上，也可能是你的服务器没有连接目录。有社群的链接，可以粘贴到上面打开。'**
  String get directoryUnavailable;

  /// Heading of the tags of a public community on its page; tapping one looks for others with the same tag.
  ///
  /// In zh, this message translates to:
  /// **'标签'**
  String get directoryTags;
}

class _DirectoryLocalizationsDelegate
    extends LocalizationsDelegate<DirectoryLocalizations> {
  const _DirectoryLocalizationsDelegate();

  @override
  Future<DirectoryLocalizations> load(Locale locale) {
    return SynchronousFuture<DirectoryLocalizations>(
      lookupDirectoryLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_DirectoryLocalizationsDelegate old) => false;
}

DirectoryLocalizations lookupDirectoryLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return DirectoryLocalizationsEn();
    case 'zh':
      return DirectoryLocalizationsZh();
  }

  throw FlutterError(
    'DirectoryLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
