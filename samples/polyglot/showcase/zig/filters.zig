//! Pixel filters for the polyglot showcase, written in Zig and linked into
//! the Rust program as a static library (build.rs runs `zig build-lib`).
//!
//! The interface is the C ABI: `export fn` with C types only, declared
//! again on the Rust side (src/native.rs).  The pixels are the Rust
//! program's `Vec<u32>` (0xAARRGGBB, row by row), *lent* for the time of a
//! call: Zig reads and writes them in place and keeps no pointer once it
//! returns.  Errors are status codes (`Status`, an `enum(c_int)`) that Rust
//! turns into a `Result`; Zig's error unions never cross the boundary.
//!
//!     zig test zig/filters.zig      # the tests at the end of this file

const std = @import("std");
const builtin = @import("builtin");

/// What a call did; Rust's `FilterError` has the same numbers.
pub const Status = enum(c_int) {
    ok = 0,
    /// `len` is not `width * height`.
    bad_size = 1,
    /// The blur radius is 0 or larger than 64.
    bad_radius = 2,
    /// The progress callback asked to stop.
    cancelled = 3,
    /// No memory for the work buffer.
    no_memory = 4,
};

/// A progress callback: rows and columns done, of `total`; it returns
/// false to cancel.  `user` is the caller's pointer, passed back as is
/// (Rust passes its closure there).
pub const Progress = ?*const fn (user: ?*anyopaque, done: u32, total: u32) callconv(.c) bool;

/// The library's name and Zig's version: a static string, which the caller
/// must not free.
export fn pf_version() [*:0]const u8 {
    return "filters.zig, built with Zig " ++ builtin.zig_version_string;
}

/// CRC-32 (IEEE, the one zip and PNG use) of `len` bytes: Zig's standard
/// library does the work.
export fn pf_crc32(data: [*]const u8, len: usize) u32 {
    return std.hash.Crc32.hash(data[0..len]);
}

/// Gray: each pixel's luma (ITU-R BT.601 weights), alpha kept.
export fn pf_grayscale(pixels: [*]u32, len: usize, width: u32, height: u32) Status {
    const px = slice(pixels, len, width, height) orelse return .bad_size;
    for (px) |*p| {
        const c = unpack(p.*);
        // Integer weights (sum 1000) keep it exact and fast.
        const y: u32 = (299 * @as(u32, c.r) + 587 * @as(u32, c.g) + 114 * @as(u32, c.b) + 500) / 1000;
        p.* = pack(c.a, @intCast(y), @intCast(y), @intCast(y));
    }
    return .ok;
}

/// The negative: each color channel inverted, alpha kept.
export fn pf_invert(pixels: [*]u32, len: usize, width: u32, height: u32) Status {
    const px = slice(pixels, len, width, height) orelse return .bad_size;
    for (px) |*p| p.* ^= 0x00FF_FFFF;
    return .ok;
}

/// A box blur of `radius` (1 to 64): a horizontal pass, then a vertical
/// one, each a running sum (so the cost does not grow with the radius).
/// `progress` (may be null) hears after each row and each column.
export fn pf_box_blur(pixels: [*]u32, len: usize, width: u32, height: u32, radius: u32, progress: Progress, user: ?*anyopaque) Status {
    const px = slice(pixels, len, width, height) orelse return .bad_size;
    if (radius == 0 or radius > 64) return .bad_radius;
    if (px.len == 0) return .ok;
    // One line of work space, as long as the longer side.  Zig has no
    // global allocator: the page allocator asks the OS directly, so the
    // library needs nothing from libc.
    const n = @max(width, height);
    const line = std.heap.page_allocator.alloc(u32, n) catch return .no_memory;
    defer std.heap.page_allocator.free(line);
    const total = width + height;
    var y: u32 = 0;
    while (y < height) : (y += 1) {
        const row = px[y * width ..][0..width];
        @memcpy(line[0..width], row);
        blurLine(line[0..width], row, 1, radius);
        if (!report(progress, user, y + 1, total)) return .cancelled;
    }
    var x: u32 = 0;
    while (x < width) : (x += 1) {
        for (0..height) |i| line[i] = px[i * width + x];
        blurLine(line[0..height], px[x..], width, radius);
        if (!report(progress, user, height + x + 1, total)) return .cancelled;
    }
    return .ok;
}

/// Blurs `src` into `dst[0]`, `dst[stride]`, `dst[2 * stride]`...: the mean
/// of the pixels within `radius`, the edges clamped.
fn blurLine(src: []const u32, dst: []u32, stride: usize, radius: u32) void {
    const r: i64 = radius;
    const last: i64 = @intCast(src.len - 1);
    const count: u32 = 2 * radius + 1;
    var sum = [4]u32{ 0, 0, 0, 0 };
    // The window around the first pixel.
    var i: i64 = -r;
    while (i <= r) : (i += 1) add(&sum, src[@intCast(std.math.clamp(i, 0, last))], 1);
    for (0..src.len) |k| {
        dst[k * stride] = pack(@intCast(sum[0] / count), @intCast(sum[1] / count), @intCast(sum[2] / count), @intCast(sum[3] / count));
        // Slide: drop the leftmost pixel, take the next one on the right.
        const ki: i64 = @intCast(k);
        add(&sum, src[@intCast(std.math.clamp(ki - r, 0, last))], -1);
        add(&sum, src[@intCast(std.math.clamp(ki + r + 1, 0, last))], 1);
    }
}

fn add(sum: *[4]u32, p: u32, sign: i2) void {
    const c = unpack(p);
    const v = [4]u32{ c.a, c.r, c.g, c.b };
    for (sum, v) |*s, x| s.* = if (sign > 0) s.* + x else s.* - x;
}

fn report(progress: Progress, user: ?*anyopaque, done: u32, total: u32) bool {
    const f = progress orelse return true;
    return f(user, done, total);
}

/// The pixels as a slice, when `len` is `width * height`.
fn slice(pixels: [*]u32, len: usize, width: u32, height: u32) ?[]u32 {
    if (@as(usize, width) * height != len) return null;
    return pixels[0..len];
}

const Argb = struct { a: u8, r: u8, g: u8, b: u8 };

fn unpack(p: u32) Argb {
    return .{ .a = @truncate(p >> 24), .r = @truncate(p >> 16), .g = @truncate(p >> 8), .b = @truncate(p) };
}

fn pack(a: u8, r: u8, g: u8, b: u8) u32 {
    return @as(u32, a) << 24 | @as(u32, r) << 16 | @as(u32, g) << 8 | b;
}

test "crc32 of the classic check string" {
    const s = "123456789";
    try std.testing.expectEqual(@as(u32, 0xCBF43926), pf_crc32(s.ptr, s.len));
}

test "grayscale and invert keep alpha" {
    var px = [_]u32{ 0x80FF0000, 0xFF00FF00 };
    try std.testing.expectEqual(Status.ok, pf_grayscale(&px, 2, 2, 1));
    try std.testing.expectEqual(@as(u32, 0x804C4C4C), px[0]);
    try std.testing.expectEqual(Status.ok, pf_invert(&px, 2, 2, 1));
    try std.testing.expectEqual(@as(u32, 0x80B3B3B3), px[0]);
    try std.testing.expectEqual(Status.bad_size, pf_invert(&px, 2, 3, 1));
}

test "blur of a flat image changes nothing" {
    var px: [12]u32 = @splat(0xFF102030);
    try std.testing.expectEqual(Status.ok, pf_box_blur(&px, 12, 4, 3, 2, null, null));
    for (px) |p| try std.testing.expectEqual(@as(u32, 0xFF102030), p);
    try std.testing.expectEqual(Status.bad_radius, pf_box_blur(&px, 12, 4, 3, 0, null, null));
}
