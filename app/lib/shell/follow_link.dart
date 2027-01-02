// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/app.dart';
import '../core_api/generated/api/error.dart';
import '../design/design.dart';
import '../features/backup/l10n/backup_localizations.dart';
import '../features/common/common.dart';
import '../features/communities/preview_page.dart';
import '../features/messages/person_page.dart';
import '../features/moving/l10n/moving_localizations.dart';
import '../features/scan/l10n/scan_localizations.dart';
import 'core_scope.dart';
import 'navigation.dart';
import 'opened_links.dart';
import 'website.dart';

/// Error codes of `UsirApp.openLink`.
abstract final class LinkErrorCodes {
  /// It is one of ours, but not complete or not right.
  static const malformed = 'USIR_LINK_MALFORMED';

  /// It is the QR code of a new phone whose app is newer or older than this
  /// one.
  static const newerVersion = 'USIR_LINK_NEWER_VERSION';
}

/// The page that shows what [link], the text of a link or a QR code, is
/// about; [target] is what `UsirApp.openLink` made of it. Null when there is
/// no page for it. The page itself asks the user before it asks a server
/// that is not theirs (`askFirst`).
Widget? pageOfLink(String link, LinkTarget target) => switch (target) {
  LinkTarget_User() => PersonPage(link: link, target: target),
  LinkTarget_Community() => CommunityPreviewPage.ofLink(target),
  LinkTarget_VerifiedInPerson() ||
  LinkTarget_AnotherAccount() ||
  LinkTarget_Migration() ||
  LinkTarget_LoginCallback() ||
  LinkTarget_Web() ||
  LinkTarget_NotHere() => null,
};

/// Goes where [link] leads, the text of a link or a QR code: to the page of a
/// person or a community ([pageOfLink]), on top of the current page, or in
/// its place with [replace]; to the browser when the user agrees; and where
/// it leads nowhere, a dialog says why.
///
/// [entry] is where the text comes from (`contracts/formats/links.md`,
/// "入口"): the camera, a link that was opened or the clipboard. The pages for
/// verifying somebody in person and for moving to a new phone have entries of
/// their own and see to the answers themselves.
Future<void> followLink(
  BuildContext context, {
  required String link,
  required LinkEntry entry,
  bool replace = false,
}) async {
  assert(
    entry is! LinkEntry_InPersonScan && entry is! LinkEntry_MigrationScan,
    'those pages have more to say about the answer',
  );
  final texts = ScanLocalizations.of(context);
  final from = entry is LinkEntry_Scan ? 'code' : 'link';
  final LinkTarget target;
  try {
    target = await CoreScope.of(context).openLink(link: link, entry: entry);
  } on UsirError catch (error) {
    if (!context.mounted) return;
    final malformed = error.code == LinkErrorCodes.malformed;
    return tell(
      context,
      title: malformed
          ? texts.scanMalformedTitle(from)
          : errorText(context, error),
      text: malformed ? texts.scanMalformedText : null,
    );
  }
  if (!context.mounted) return;
  if (pageOfLink(link, target) case final page?) {
    await (replace
        ? replacePageOf<void>(context, page)
        : openPage<void>(context, page));
    return;
  }
  switch (target) {
    case LinkTarget_Web(:final url, :final host):
      final open = await confirm(
        context,
        title: texts.scanWebTitle,
        text: texts.scanWebText,
        details: _Address(url: url, host: host),
        confirmLabel: texts.scanWebOpen,
      );
      if (open && context.mounted) await openAddress(context, url);
    case LinkTarget_NotHere(kind: LinkKind.migration):
      await tell(
        context,
        title: texts.scanMigrationTitle,
        text: texts.scanMigrationText(
          BackupLocalizations.of(context).backupTitle,
          MovingLocalizations.of(context).movingSend,
        ),
      );
    // The answer of a login service, for the page that waits for it, if any
    // does (`OpenedLinks`).
    case LinkTarget_LoginCallback() ||
            LinkTarget_NotHere(kind: LinkKind.loginCallback)
        when entry is LinkEntry_Opened:
      break;
    case LinkTarget_NotHere() ||
        LinkTarget_LoginCallback() ||
        // They have pages.
        LinkTarget_User() ||
        LinkTarget_Community() ||
        // Not from these entries.
        LinkTarget_VerifiedInPerson() ||
        LinkTarget_AnotherAccount() ||
        LinkTarget_Migration():
      await tell(
        context,
        title: texts.scanUnknownTitle(from),
        text: texts.scanUnknownText,
      );
  }
}

/// Follows the links that the user opens somewhere outside of the app, for as
/// long as [child] is there: the tabs, which need an account just as the
/// pages of the links do.
class FollowOpenedLinks extends StatefulWidget {
  const FollowOpenedLinks({super.key, required this.child});

  /// The first page with an account.
  final Widget child;

  @override
  State<FollowOpenedLinks> createState() => _FollowOpenedLinksState();
}

class _FollowOpenedLinksState extends State<FollowOpenedLinks> {
  ValueNotifier<String?>? _waiting;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final waiting = OpenedLinks.waitingOf(context);
    if (identical(waiting, _waiting)) return;
    _waiting?.removeListener(_follow);
    _waiting = waiting..addListener(_follow);
    // One may have been waiting for the account.
    WidgetsBinding.instance.addPostFrameCallback((_) => _follow());
  }

  @override
  void dispose() {
    _waiting?.removeListener(_follow);
    super.dispose();
  }

  void _follow() {
    final link = _waiting?.value;
    if (link == null || !mounted) return;
    _waiting!.value = null;
    followLink(context, link: link, entry: const LinkEntry.opened());
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// A web address as it is, with the host on a line of its own above it: an
/// address that only looks like a known one gives itself away there.
class _Address extends StatelessWidget {
  const _Address({required this.url, required this.host});

  final String url;
  final String host;

  @override
  Widget build(BuildContext context) {
    final texts = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Gaps.xs,
      children: [
        WholeText(host, style: texts.titleMedium),
        Text(
          url,
          style: texts.bodyMedium!.copyWith(
            color: UsirColors.of(context).muted,
          ),
        ),
      ],
    );
  }
}
