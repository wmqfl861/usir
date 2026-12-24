// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/updates.dart';
import '../../design/design.dart';
import '../../platform/updates.dart';
import '../../shell/languages.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/updates_scope.dart';
import '../../shell/user_action.dart';
import '../../shell/website.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import 'l10n/updates_localizations.dart';

/// The error codes that only updates have (`usir_ffi::api::updates`).
abstract final class UpdateErrorCodes {
  /// What the website has is not by the project, or it is broken.
  static const listRefused = 'USIR_UPDATE_LIST_REFUSED';

  /// What came is not what the project published; it is gone again.
  static const packageRefused = 'USIR_UPDATE_PACKAGE_REFUSED';
}

/// Whether there is a newer version of the app, what is new in it, and the
/// way to get it. Only an app that brings its own updates has this page
/// ([UpdatesScope]).
class UpdatePage extends StatefulWidget {
  const UpdatePage({super.key, this.comesFirst = false});

  /// Whether the app has opened the page by itself, before the user goes on
  /// with a version that is too old. They still can: a phone that does not
  /// get the newer one must not keep them from their messages.
  final bool comesFirst;

  @override
  State<UpdatePage> createState() => _UpdatePageState();
}

class _UpdatePageState extends State<UpdatePage> {
  final _look = UserAction();
  final _install = UserAction();
  AppUpdates? _updates;

  /// Whether the version has been downloaded since the page is open.
  bool _isHere = false;

  /// Whether the phone has not gone on with it.
  bool _isWaiting = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final updates = UpdatesScope.of(context)!;
    if (identical(updates, _updates)) return;
    final isFirst = _updates == null;
    _updates = updates;
    if (isFirst && !widget.comesFirst) _onLook();
  }

  @override
  void dispose() {
    _look.dispose();
    _install.dispose();
    super.dispose();
  }

  Future<void> _onLook() => _look.run(_updates!.look);

  Future<void> _onInstall() => _install.run(() async {
    if (_isWaiting) setState(() => _isWaiting = false);
    final goesOn = await _updates!.update();
    if (!mounted) return;
    setState(() {
      _isHere = true;
      _isWaiting = !goesOn;
    });
  });

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      _updates!.newest,
      _updates!.progress,
      _look,
      _install,
    ]),
    builder: (context, _) => switch (_updates!.newest.value) {
      null => _none(context),
      AppUpdate(needsSdk: final sdk?) && final newest => _notHere(
        context,
        newest,
        sdk,
      ),
      final newest => _newer(context, newest),
    },
  );

  Widget _none(BuildContext context) {
    final texts = UpdatesLocalizations.of(context);
    final again = UsirButton(
      key: const Key('updates.look'),
      label: texts.updatesLookAgain,
      rank: ButtonRank.secondary,
      onPressed: _onLook,
    );
    if (_look.running) {
      return StepPage(
        heading: texts.updatesTitle,
        children: [ProgressLine(label: texts.updatesLooking)],
      );
    }
    if (_look.error case final error?) {
      return StepPage(
        heading: texts.updatesTitle,
        actions: [again],
        children: [ErrorNotice(error: error, text: _errorText(context, error))],
      );
    }
    return StepPage(
      heading: texts.updatesNone,
      intro: texts.updatesNoneText,
      actions: [again],
    );
  }

  Widget _newer(BuildContext context, AppUpdate newest) {
    final texts = UpdatesLocalizations.of(context);
    final isTooOld = newest.mandatory;
    final part = _updates!.progress.value;
    final isComing = part != null || _install.running;
    return StepPage(
      heading: isTooOld ? texts.updatesTooOld : texts.updatesNew,
      intro: isTooOld ? texts.updatesTooOldText : null,
      actions: [
        isComing
            ? UsirButton(
                key: const Key('updates.stop'),
                label: texts.updatesStop,
                rank: ButtonRank.secondary,
                onPressed: _updates!.cancel,
              )
            : UsirButton(
                key: const Key('updates.install'),
                label: _isHere ? texts.updatesInstallNow : texts.updatesInstall,
                onPressed: _onInstall,
              ),
        if (widget.comesFirst)
          UsirButton(
            key: const Key('updates.later'),
            label: texts.updatesLater,
            rank: ButtonRank.plain,
            onPressed: () => closePage(context),
          ),
      ],
      children: [
        if (isComing)
          _Coming(size: newest.size, part: part)
        else if (_install.error case final error?)
          ErrorNotice(error: error, text: _errorText(context, error))
        else if (_isWaiting)
          NoticeCard(
            title: texts.updatesReady,
            text: texts.updatesReadyText,
            announce: true,
            actions: [
              UsirButton(
                key: const Key('updates.website'),
                label: texts.updatesWebsite,
                rank: ButtonRank.plain,
                expand: false,
                onPressed: () => openWebsite(context, WebsitePage.download),
              ),
            ],
          )
        else
          NoticeCard(text: texts.updatesHow),
        _WhatIsNew(update: newest),
      ],
    );
  }

  Widget _notHere(BuildContext context, AppUpdate newest, int sdk) {
    final texts = UpdatesLocalizations.of(context);
    final version = newest.versionName;
    final android = androidVersion(sdk);
    return StepPage(
      heading: texts.updatesNotHere,
      intro: newest.mandatory
          ? texts.updatesStuckText(
              version,
              android,
              BackupLocalizations.of(context).backupTitle,
            )
          : texts.updatesNotHereText(version, android),
      actions: [
        UsirButton(
          key: const Key('updates.goOn'),
          label: texts.updatesGoOn,
          onPressed: () => closePage(context),
        ),
      ],
    );
  }

  static String _errorText(BuildContext context, UsirError error) {
    final texts = UpdatesLocalizations.of(context);
    return switch (error.code) {
      UpdateErrorCodes.listRefused => texts.updatesListRefused,
      UpdateErrorCodes.packageRefused => texts.updatesPackageRefused,
      _ => errorText(context, error),
    };
  }
}

/// How much of the version has come. The phone does not fall asleep
/// meanwhile, which would stop the download.
class _Coming extends StatelessWidget {
  const _Coming({required this.size, required this.part});

  /// How big it is, in bytes.
  final BigInt size;

  /// How much is here, from 0 to 1; null while nobody knows.
  final double? part;

  @override
  Widget build(BuildContext context) {
    final texts = UpdatesLocalizations.of(context);
    final total = size.toInt();
    return KeepScreenOn(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.l,
        children: [
          ProgressLine(
            label: texts.updatesDownloading,
            value: part,
            detail: switch (part) {
              null => null,
              final part => texts.updatesProgress(
                byteSize(context, (part * total).round()),
                byteSize(context, total),
              ),
            },
          ),
          Text(
            texts.updatesStay,
            style: Theme.of(context).textTheme.bodyMedium!
                .copyWith(color: UsirColors.of(context).muted),
          ),
        ],
      ),
    );
  }
}

/// What the project says is new in the version, and its date and size.
class _WhatIsNew extends StatelessWidget {
  const _WhatIsNew({required this.update});

  final AppUpdate update;

  @override
  Widget build(BuildContext context) {
    final texts = UpdatesLocalizations.of(context);
    final language = languageTag(Localizations.localeOf(context));
    final notes = update.notes[language] ?? update.notes['en']!;
    final published = DateTime.fromMillisecondsSinceEpoch(update.publishedAtMs);
    return Section(
      title: texts.updatesNotes,
      footer: texts.updatesFacts(
        update.versionName,
        fullDate(context, published),
        byteSize(context, update.size.toInt()),
      ),
      children: [
        for (final line in notes.split('\n'))
          if (line.trim() case final note when note.isNotEmpty)
            SectionRow(title: note),
      ],
    );
  }
}

/// What people call the version of Android with the API level [sdk], from
/// that on which the app itself needs. Since Android 13 every number has one
/// level.
String androidVersion(int sdk) => switch (sdk) {
  24 => '7.0',
  25 => '7.1',
  26 => '8.0',
  27 => '8.1',
  32 => '12L',
  < 32 => '${sdk - 19}',
  _ => '${sdk - 20}',
};
