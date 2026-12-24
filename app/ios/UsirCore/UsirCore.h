// SPDX-License-Identifier: AGPL-3.0-only
//
// The functions of the core library that Swift calls
// (core/usir-notify/src/ios.rs). Notice.swift is the way to use them.
// Xcode wants a header with the name of the framework, to make its module of.

#include <stdint.h>

/// What the notification for a push says, as JSON. Blocks the calling thread
/// for limit_ms at most. Every text ends with a zero byte; the answer goes
/// back to usir_notice_free.
char *_Nonnull usir_notice(const char *_Nonnull data_dir, const char *_Nonnull room, const char *_Nonnull event,
                           uint32_t limit_ms);

/// Frees an answer of usir_notice.
void usir_notice_free(char *_Nonnull text);
