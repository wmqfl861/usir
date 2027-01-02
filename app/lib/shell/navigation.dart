// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

/// Opens [page] on top of the current one; completes with what [closePage]
/// gave when it closes. [modal] pages come up from below and close with a
/// cross: something to finish or to leave, such as the scanner. One that is
/// there [atOnce] does not move in: the app starts with it.
///
/// Pages are opened by their class, with what they need in the constructor.
/// There are no names or paths for them: links and notifications go through
/// `UsirApp.openLink`, never to a page directly.
Future<T?> openPage<T>(
  BuildContext context,
  Widget page, {
  bool modal = false,
  bool atOnce = false,
}) =>
    Navigator.of(context).push<T>(_routeOf(page, modal: modal, atOnce: atOnce));

/// Opens [page] in place of the current one.
Future<T?> replacePage<T>(BuildContext context, Widget page) =>
    Navigator.of(context).pushReplacement<T, void>(_routeOf(page));

/// Opens [page] in place of every page above the first: the ones before it
/// are over, and going back leads to the first page.
///
/// A page that [stays] is the last word about what is over, such as the
/// account that the user has just deleted: only they close it, or another one
/// that stays. Without that it goes with the others when the app comes to
/// another first page.
Future<T?> openOverFirstPage<T>(
  BuildContext context,
  Widget page, {
  bool stays = false,
}) => Navigator.of(context).pushAndRemoveUntil<T>(
  _routeOf(page, stays: stays),
  stays ? (route) => route.isFirst : _staysOverTabs,
);

_PageRoute<T> _routeOf<T>(
  Widget page, {
  bool modal = false,
  bool stays = false,
  bool atOnce = false,
}) => _PageRoute<T>(
  builder: (context) => page,
  fullscreenDialog: modal,
  settings: RouteSettings(arguments: _Opened(page, stays: stays)),
  atOnce: atOnce,
);

/// The route of a page that one of the functions here opened.
class _PageRoute<T> extends MaterialPageRoute<T> {
  _PageRoute({
    required super.builder,
    required super.fullscreenDialog,
    required super.settings,
    required this.atOnce,
  });

  /// Whether it is there without moving in. It moves out as any other.
  final bool atOnce;

  @override
  Duration get transitionDuration =>
      atOnce ? Duration.zero : super.transitionDuration;

  /// See [PageResult].
  T? result;

  @override
  T? get currentResult => result;

  /// What is below it, as the navigator says each time that it changes.
  Route<dynamic>? below;

  @override
  void didChangePrevious(Route<dynamic>? previousRoute) {
    super.didChangePrevious(previousRoute);
    below = previousRoute;
  }
}

/// Settles what the page around it closes with, whichever way the user leaves
/// it from now on: what the page was opened for is done, and the arrow at the
/// top and the phone's own way back say so as well as its button does. Does
/// nothing on a page from which nobody waits for a [T].
class PageResult<T extends Object> extends StatefulWidget {
  const PageResult({super.key, required this.result, required this.child});

  /// What [closePage] gives where it is told nothing else.
  final T result;

  /// The page, or what it shows by now.
  final Widget child;

  @override
  State<PageResult<T>> createState() => _PageResultState<T>();
}

class _PageResultState<T extends Object> extends State<PageResult<T>> {
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _settle();
  }

  @override
  void didUpdateWidget(PageResult<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    _settle();
  }

  void _settle() {
    if (ModalRoute.of(context) case final _PageRoute<T> route) {
      route.result = widget.result;
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// What a route knows of the page that one of the functions here opened.
class _Opened {
  const _Opened(this.page, {required this.stays});

  final Widget page;

  /// See [openOverFirstPage].
  final bool stays;
}

/// The page that the user has in front of them, if one of the functions here
/// opened it; null for the first page and a dialog.
Widget? pageOnTop(BuildContext context) {
  Object? opened;
  Navigator.of(context).popUntil((route) {
    opened = route.settings.arguments;
    // Closes nothing.
    return true;
  });
  return switch (opened) {
    _Opened(:final page) => page,
    _ => null,
  };
}

/// Closes the current page, or the dialog on top of it, with [result].
void closePage<T>(BuildContext context, [T? result]) =>
    Navigator.of(context).pop<T>(result);

/// Closes the page around [context] with [result], for a page that waited
/// for the core library: the app may have gone on meanwhile. Does nothing
/// when the page is closed already, and leaves alone what came on top of it.
void closePageOf<T>(BuildContext context, [T? result]) {
  final route = ModalRoute.of(context);
  if (route == null || !route.isActive) return;
  final navigator = Navigator.of(context);
  if (route.isCurrent) {
    navigator.pop<T>(result);
  } else {
    navigator.removeRoute(route, result);
  }
}

/// [replacePage] for a page that waited for the core library: the app may
/// have gone on meanwhile. What came on top of the page around [context]
/// stays there, and [page] is below it. Does nothing when the page is closed
/// already.
///
/// [overFirst] closes the pages between that one and the first as well, as
/// [openOverFirstPage] does.
Future<T?> replacePageOf<T>(
  BuildContext context,
  Widget page, {
  bool overFirst = false,
}) async {
  final route = ModalRoute.of(context);
  if (route == null || !route.isActive) return null;
  if (route.isCurrent) {
    return overFirst
        ? openOverFirstPage<T>(context, page)
        : replacePage<T>(context, page);
  }
  final navigator = Navigator.of(context);
  final instead = _routeOf<T>(page);
  navigator.replace<T>(oldRoute: route, newRoute: instead);
  if (overFirst) _closeBelow(instead, downTo: _staysOverTabs);
  return instead.popped;
}

/// [backToTabs] for a page that waited for the core library: what came on top
/// of the one around [context] meanwhile stays there.
void backToTabsFrom(BuildContext context) =>
    _closeDownTo(_staysOverTabs, context);

/// Closes the page around [context] and those below it, down to the first
/// that is meant by [downTo]. What is on top stays.
void _closeDownTo(RoutePredicate downTo, BuildContext context) {
  final route = ModalRoute.of(context);
  if (route == null || !route.isActive || downTo(route)) return;
  final navigator = Navigator.of(context);
  if (route.isCurrent) return navigator.popUntil(downTo);
  if (route is _PageRoute<dynamic>) _closeBelow(route, downTo: downTo);
  navigator.removeRoute(route);
}

/// Closes the pages below [route], but for the first that is meant by
/// [downTo] and what is below that.
void _closeBelow(_PageRoute<dynamic> route, {required RoutePredicate downTo}) {
  for (
    var below = route.below;
    below != null && !downTo(below);
    below = route.below
  ) {
    route.navigator!.removeRoute(below);
  }
}

/// Closes every page above the one around [context], for a page whose own
/// next step comes after what the user has done on them. Does nothing when
/// that page is closed already.
///
/// [from] is around the one of them that the user is through with, where that
/// has waited for the core library: what came on top of it meanwhile stays
/// there.
void backToPage(BuildContext context, {BuildContext? from}) {
  final page = ModalRoute.of(context);
  if (page == null || !page.isActive) return;
  bool isPage(Route<dynamic> route) => identical(route, page);
  from == null
      ? Navigator.of(context).popUntil(isPage)
      : _closeDownTo(isPage, from);
}

/// Closes every page above the tabs, but for one that stays
/// ([openOverFirstPage]).
void backToTabs(BuildContext context) =>
    Navigator.of(context).popUntil(_staysOverTabs);

/// Whether [route] is still there once the app is back at the tabs.
bool _staysOverTabs(Route<dynamic> route) => switch (route.settings.arguments) {
  _Opened(stays: true) => true,
  _ => route.isFirst,
};
