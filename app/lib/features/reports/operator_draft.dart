// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/reports.dart';
import '../../shell/user_action.dart';
import 'operator_subject.dart';
import 'report_texts.dart';

/// A report to the operators of servers while the user makes it up. All of
/// it stays when they go back to choose another reason, above all that the
/// other server is not to get it.
class OperatorDraft extends ChangeNotifier {
  OperatorDraft(this.subject, [Iterable<Evidence> messages = const []])
    : choice = EvidenceChoice(messages),
      _withNote = subject.note != null;

  /// What the user reports.
  final OperatorSubject subject;

  /// The messages that go with it.
  final EvidenceChoice choice;

  /// What the user adds.
  final comment = TextEditingController();

  /// Sends it, see [submit].
  final send = UserAction();

  bool _withNote;
  bool _forward = true;
  bool _disposed = false;

  // Both by [forward].
  final _recipients = <bool, List<OperatorRecipient>>{};
  final _errors = <bool, UsirError>{};

  /// Whether the note of a request goes with it, which is what the user
  /// reports for lack of any message.
  bool get withNote => _withNote;
  set withNote(bool withNote) {
    _withNote = withNote;
    send.clear();
    notifyListeners();
  }

  /// The message that kept the report from going out, if [send] has that
  /// error and says which one it was.
  Evidence? get differing => switch (send.error) {
    UsirError(code: OperatorErrorCodes.messageDiffers, :final params) =>
      choice.byId(params?.messageId),
    _ => null,
  };

  /// Whether the other server gets it, too.
  bool get forward => _forward;

  /// Who gets it, the operator of the user's server first; `null` as long as
  /// the server has not said so.
  List<OperatorRecipient>? get recipients => _recipients[_forward];

  /// Why nobody knows who would get it.
  UsirError? get error => recipients == null ? _errors[_forward] : null;

  /// Everybody who can get it, as far as the server has said so.
  List<OperatorRecipient> get everybody => _recipients[true] ?? const [];

  /// Changes [forward], and asks [reports] who gets it then.
  Future<void> setForward(bool forward, ReportsApi reports) async {
    _forward = forward;
    send.clear();
    notifyListeners();
    if (recipients == null) await ask(reports);
  }

  /// Asks [reports] who gets it with [forward] as it is now. That can take a
  /// while, and the user may change it meanwhile.
  Future<void> ask(ReportsApi reports) async {
    final forward = _forward;
    _errors.remove(forward);
    notifyListeners();
    try {
      _recipients[forward] = await reports.recipients(
        target: subject.target(),
        forward: forward,
      );
    } on UsirError catch (error) {
      _errors[forward] = error;
    }
    // The page may be gone by the time the server answers.
    if (!_disposed) notifyListeners();
  }

  /// Sends it for [reason]. Without a receipt, [send] has the error, or it is
  /// on its way already.
  Future<OperatorReceipt?> submit(
    ReportReason reason,
    ReportsApi reports,
  ) async {
    final added = comment.text.trim();
    OperatorReceipt? receipt;
    await send.run(() async {
      receipt = await reports.submit(
        report: OperatorReport(
          target: subject.target(
            messages: choice.messages,
            withNote: _withNote,
          ),
          reason: reason,
          comment: added.isEmpty ? null : added,
          forward: _forward,
        ),
      );
    });
    return receipt;
  }

  @override
  void dispose() {
    _disposed = true;
    choice.dispose();
    comment.dispose();
    send.dispose();
    super.dispose();
  }
}
