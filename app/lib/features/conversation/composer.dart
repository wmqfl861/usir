// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';

/// What the user writes in a conversation: the text and the message that it
/// answers. What is not sent stays on the phone as a draft.
class Composer extends ChangeNotifier {
  Composer(this._conversation, {required this.find}) {
    text.addListener(_changed);
    _load();
  }

  /// The longest text in characters, as the core library counts them.
  static const maxLength = 10000;

  /// How long the user pauses before the draft is stored.
  static const _pause = Duration(seconds: 1);

  final Conversation _conversation;

  /// Looks for a message among those that are loaded.
  final MessageView? Function(String messageId) find;

  /// The text and where the cursor is.
  final text = TextEditingController();

  /// The message that the text answers.
  String? get replyTo => _replyTo;
  String? _replyTo;

  /// That message as it is now; `null` when it is not loaded.
  MessageView? get answered => switch (_replyTo) {
    null => null,
    final id => find(id) ?? _answered,
  };
  MessageView? _answered;

  /// Why the last message did not go; it is back in the field.
  UsirError? get error => _error;
  UsirError? _error;

  String _lastText = '';
  Draft? _saved;
  Timer? _timer;
  bool _disposed = false;

  /// By how many characters the text is too long.
  int get over {
    // Nothing is longer in characters than it is in units.
    if (text.text.length <= maxLength) return 0;
    final over = text.text.trim().runes.length - maxLength;
    return over > 0 ? over : 0;
  }

  /// Whether there is no text, or nothing but spaces.
  bool get isEmpty => text.text.trim().isEmpty;

  /// Whether there is something to send.
  bool get ready => !isEmpty && over == 0;

  /// The text answers [message] from now on.
  void answer(MessageView message) {
    _replyTo = message.messageId;
    _answered = message;
    _changed(always: true);
  }

  /// The text answers nothing any more.
  void answerNothing() {
    _replyTo = _answered = null;
    _changed(always: true);
  }

  /// Puts [inserted] where the cursor is, in place of what is selected.
  void insert(String inserted) {
    final value = text.value;
    final place = value.selection.isValid
        ? value.selection
        : TextSelection.collapsed(offset: value.text.length);
    text.value = TextEditingValue(
      text: value.text.replaceRange(place.start, place.end, inserted),
      selection: TextSelection.collapsed(offset: place.start + inserted.length),
    );
  }

  /// Deletes what is selected, or the character before the cursor.
  void deleteBefore() {
    final value = text.value;
    var place = value.selection.isValid
        ? value.selection
        : TextSelection.collapsed(offset: value.text.length);
    if (place.isCollapsed) {
      if (place.start == 0) return;
      final last = value.text.substring(0, place.start).characters.last;
      place = place.copyWith(baseOffset: place.start - last.length);
    }
    text.value = TextEditingValue(
      text: value.text.replaceRange(place.start, place.end, ''),
      selection: TextSelection.collapsed(offset: place.start),
    );
  }

  /// Sends the text. True once the core library has it: it goes out by
  /// itself then. Otherwise the text is back in the field, and [error] says
  /// why.
  Future<bool> send() async {
    if (!ready) return false;
    final written = text.text;
    final (replyTo, answered) = (_replyTo, _answered);
    _error = null;
    _replyTo = _answered = null;
    text.clear();
    try {
      await _conversation.send(
        message: NewMessage(
          content: NewContent.text(text: written, mentions: const []),
          replyTo: replyTo,
        ),
      );
      _save();
      return true;
    } on UsirError catch (error) {
      if (_disposed) return false;
      // The user may have gone on writing.
      final since = text.text;
      final both = since.isEmpty ? written : '$written\n$since';
      _replyTo ??= replyTo;
      _answered ??= answered;
      text.value = TextEditingValue(
        text: both,
        selection: TextSelection.collapsed(offset: both.length),
      );
      _error = error;
      notifyListeners();
      return false;
    }
  }

  /// Sends something besides the text, which stays: as the answer, where
  /// there is a message to answer. Fails as [Conversation.send] does.
  Future<void> attach(NewContent content) async {
    final replyTo = _replyTo;
    await _conversation.send(
      message: NewMessage(content: content, replyTo: replyTo),
    );
    if (!_disposed && replyTo != null && replyTo == _replyTo) answerNothing();
  }

  /// Stores the draft now, before the conversation goes away.
  void save() {
    if (_timer?.isActive ?? false) _save();
  }

  Future<void> _load() async {
    try {
      final draft = await _conversation.draft();
      // The user may have been faster.
      if (_disposed || draft == null || text.text.isNotEmpty) return;
      _saved = draft;
      _replyTo ??= draft.replyTo;
      _lastText = draft.text;
      text.value = TextEditingValue(
        text: draft.text,
        selection: TextSelection.collapsed(offset: draft.text.length),
      );
      notifyListeners();
    } on UsirError {
      // Then there is none.
    }
  }

  void _changed({bool always = false}) {
    // The cursor moved, and nothing else.
    if (!always && text.text == _lastText) return;
    _lastText = text.text;
    if (text.text.isNotEmpty) _error = null;
    _timer?.cancel();
    _timer = Timer(_pause, _save);
    notifyListeners();
  }

  void _save() {
    _timer?.cancel();
    final draft = text.text.trim().isEmpty && _replyTo == null
        ? null
        : Draft(text: text.text, mentions: const [], replyTo: _replyTo);
    if (draft == _saved) return;
    _saved = draft;
    // Losing a draft is not worth a word: the user sees what they wrote.
    unawaited(
      _conversation
          .saveDraft(draft: draft)
          .onError<UsirError>((error, stack) {}),
    );
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    text.dispose();
    super.dispose();
  }
}
