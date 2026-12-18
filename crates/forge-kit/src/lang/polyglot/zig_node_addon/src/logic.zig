//! The module's logic: plain Zig, which knows nothing of Node.
//! addon.zig exposes it to JavaScript; `zig build unit` tests it alone.

const std = @import("std");

/// The number of whitespace-separated words of `text`.
pub fn countWords(text: []const u8) u32 {
    var it = std.mem.tokenizeAny(u8, text, " \t\r\n\x0b\x0c");
    var n: u32 = 0;
    while (it.next() != null) n += 1;
    return n;
}

/// FNV-1a, 32 bits: a small, fast, non-cryptographic hash of bytes.
pub fn fnv1a(bytes: []const u8) u32 {
    var h: u32 = 0x811c9dc5;
    for (bytes) |b| {
        h ^= b;
        h *%= 0x01000193;
    }
    return h;
}

test countWords {
    try std.testing.expectEqual(@as(u32, 3), countWords("  one two\tthree\n"));
    try std.testing.expectEqual(@as(u32, 0), countWords(""));
}

test fnv1a {
    try std.testing.expectEqual(@as(u32, 0x811c9dc5), fnv1a(""));
    try std.testing.expectEqual(@as(u32, 0x1a47e90b), fnv1a("abc"));
}
