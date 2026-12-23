// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/task.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../communities/community_value.dart';

/// Why somebody is invited, which decides what the core library is asked for.
enum InviteKind {
  /// They applied, and the user approves that.
  approval,

  /// The user invites them.
  invitation,

  /// They are in already, but another phone did not finish inviting them into
  /// the channels.
  completion;

  Future<InviteTask> _begin(Community community, String userId) =>
      switch (this) {
        approval => community.approveApplication(userId: userId),
        invitation => community.invite(userId: userId),
        completion => community.completeInvites(userIds: [userId]),
      };
}

/// Whom to invite into which community and why. The time tells an
/// application of an account from the next one.
typedef InviteOrder = ({
  InviteKind kind,
  String communityId,
  String userId,
  int? appliedAtMs,
});

/// The invitations of one account into a community and its channels, from
/// when the user asked for them: how far they are, and what came of them.
class InviteRun extends UserTask {
  InviteRun._(this.kind) : _entered = kind == InviteKind.completion;

  /// Why they are invited.
  final InviteKind kind;

  bool _entered;
  List<InviteBatch>? _batches;

  /// Whether the invitation into the community itself is out, and only those
  /// into the channels are left.
  bool get entered => _entered;

  /// Whether every invitation is out.
  bool get complete => _batches != null && _stop == null;

  /// Why it ended before every invitation was out, unless the user stopped
  /// it.
  UsirError? get problem => error ?? _stop?.error;

  /// Whether the user stopped it after they were invited into the community.
  bool get stopped => _wasStopped && kind != InviteKind.completion && entered;

  /// Whether the user stopped it, and everything is as if they had never
  /// asked for it, or the list of unfinished invitations says what is left.
  bool get isUndone => _wasStopped && !stopped;

  bool get _wasStopped => !running && error == null && _batches == null;

  /// Where the invitations into the channels stopped.
  InviteStop? get _stop => _batches
      ?.map((batch) => batch.stopped)
      .firstWhere((stop) => stop != null, orElse: () => null);

  Future<void> _start(Future<InviteTask> Function() begin) => run(() async {
    final task = await begin();
    try {
      _batches = await follow(
        task.wait(),
        progress: task.progress().map(_note),
        stop: task.cancel,
      );
      _entered = true;
    } finally {
      task.dispose();
    }
  });

  TaskProgress _note(TaskProgress progress) {
    if (progress.done > BigInt.zero) _entered = true;
    return progress;
  }
}

/// The invitations that the user asked this phone for since the app started.
///
/// They go out one person after the other, which can take minutes, and they
/// go on when the user leaves the page on which they asked for them. So they
/// are kept here, one set for each core library, and not in the state of a
/// page: whoever comes back sees how far they are, and why some did not work.
class InviteRuns extends ChangeNotifier {
  InviteRuns._(this._core) {
    // It lives as long as the core library, so it never stops listening.
    _core.sessionState().listen(_onSession);
  }

  static final _ofCore = Expando<InviteRuns>();

  /// Those of the core library around [context].
  static InviteRuns of(BuildContext context) {
    final core = CoreScope.of(context);
    return _ofCore[core] ??= InviteRuns._(core);
  }

  final UsirApp _core;

  /// The latest comes last.
  final _runs = <InviteOrder, InviteRun>{};

  /// What came of [order]; null when the user did not ask for it, or took
  /// that back in time.
  InviteRun? operator [](InviteOrder order) => switch (_runs[order]) {
    InviteRun(isUndone: true) => null,
    final run => run,
  };

  /// Whether [run] has to wait until others are through: the core library
  /// takes one after the other.
  bool isInLine(InviteRun run) =>
      run.progress == null &&
      _runs.values
          .takeWhile((other) => !identical(other, run))
          .any((other) => other.running);

  /// Sends what [order] asks for, unless that is on its way already. What
  /// came of it before is forgotten.
  void start(InviteOrder order) {
    if (_runs[order]?.running ?? false) return;
    _runs.remove(order);
    final run = _runs[order] = InviteRun._(order.kind)
      ..addListener(notifyListeners);
    unawaited(
      run._start(
        () => withCommunity(
          _core,
          order.communityId,
          (community) => order.kind._begin(community, order.userId),
        ),
      ),
    );
  }

  /// The next account on this phone does not see what this one asked for.
  void _onSession(SessionState session) {
    if (session.phase != SessionPhase.signedOut || _runs.isEmpty) return;
    _runs.clear();
    notifyListeners();
  }

  /// Forgets what has ended of what [which] names, once the user has seen
  /// what came of it.
  void forgetEnded(bool Function(InviteOrder order) which) =>
      _runs.removeWhere((order, run) => which(order) && !run.running);
}
