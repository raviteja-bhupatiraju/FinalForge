//! Lesson 17: Packed and extern structs, layout and bits
//!
//! A normal Zig `struct` has *no guaranteed memory layout*: the compiler may
//! reorder fields and add padding to make the struct small and fast. That
//! is what you want almost always. When the bytes matter (a file format, a
//! network protocol, a hardware register, a C library) Zig offers two other
//! layouts:
//!
//! * `extern struct`: the C ABI layout of the target. Fields stay in order,
//!   each aligned as C would align it, with the same padding. Use it to share
//!   structs with C (lesson 20) or to map binary data.
//! * `packed struct`: fields are packed *bit by bit*, with no padding, into
//!   one integer called the backing integer. The first field occupies the
//!   least significant bits. A `bool` takes 1 bit, a `u3` takes 3 bits.
//!   `packed struct(u8)` states the backing integer explicitly and makes the
//!   compiler check that the fields add up to exactly 8 bits.
//!
//! Tools for looking at layout:
//!
//!   @sizeOf(T)              size in bytes (including padding)
//!   @alignOf(T)             alignment in bytes
//!   @bitSizeOf(T)           size in bits as a packed field
//!   @offsetOf(T, "field")   byte offset of a field
//!   @bitOffsetOf(T, "f")    bit offset of a field
//!
//! Converting a packed struct to and from its backing integer:
//! `@bitCast` works between any two types of the same size with a defined
//! layout, and Zig 0.17 adds `@backingInt(value)` / `@fromBackingInt(int)`,
//! which convert enums and packed structs/unions to their backing integer
//! and back without having to name the integer type.
//!
//! Endianness: multi-byte integers are stored least significant byte first
//! on little-endian machines (x86, most ARM) and most significant byte first
//! on big-endian ones (network byte order). `@byteSwap` reverses the bytes of
//! an integer; `std.mem.readInt` / `writeInt` read and write integers from
//! byte buffers in an explicit byte order, which is how portable binary
//! formats should be handled.

const std = @import("std");
const builtin = @import("builtin");

pub fn main() void {
    std.debug.print("== Normal, extern and packed layout ==\n", .{});
    std.debug.print("auto   struct {{u8, u32, u8}}: size {d}, align {d}\n", .{ @sizeOf(Auto), @alignOf(Auto) });
    std.debug.print("extern struct {{u8, u32, u8}}: size {d}, align {d}\n", .{ @sizeOf(Extern), @alignOf(Extern) });
    std.debug.print("  offsets a={d} b={d} c={d} (C padding)\n", .{ @offsetOf(Extern, "a"), @offsetOf(Extern, "b"), @offsetOf(Extern, "c") });
    std.debug.print("packed struct {{u8, u32, u8}}: {d} bits, size {d} bytes\n", .{ @bitSizeOf(Packed), @sizeOf(Packed) });

    std.debug.print("\n== Bit fields with a packed struct ==\n", .{});
    var perms: Permissions = .{ .read = true, .write = false, .exec = true, .kind = 2 };
    std.debug.print("perms = {any}\n", .{perms});
    std.debug.print("as u8: 0b{b:0>8} ({d})\n", .{ @as(u8, @bitCast(perms)), @backingInt(perms) });
    perms.write = true;
    std.debug.print("after write = true: 0b{b:0>8}\n", .{@backingInt(perms)});
    const decoded: Permissions = @fromBackingInt(0b0001_0001);
    std.debug.print("decoded 0b00010001: read={} write={} exec={} kind={d}\n", .{ decoded.read, decoded.write, decoded.exec, decoded.kind });
    std.debug.print("bit offset of kind: {d}\n", .{@bitOffsetOf(Permissions, "kind")});

    std.debug.print("\n== A hardware-style register ==\n", .{});
    const reg: Rgb565 = .{ .b = 31, .g = 0, .r = 31 };
    std.debug.print("magenta in RGB565 = 0x{x:0>4}\n", .{@backingInt(reg)});

    std.debug.print("\n== Endianness ==\n", .{});
    std.debug.print("this machine is {t}-endian\n", .{builtin.cpu.arch.endian()});
    const x: u32 = 0x11223344;
    std.debug.print("@byteSwap(0x{x}) = 0x{x}\n", .{ x, @byteSwap(x) });
    std.debug.print("@bitReverse(0b0000_0110 as u8) = 0b{b:0>8}\n", .{@bitReverse(@as(u8, 0b0000_0110))});
    var buf: [4]u8 = undefined;
    std.mem.writeInt(u32, &buf, x, .big);
    std.debug.print("big-endian bytes:    {x}\n", .{buf});
    std.mem.writeInt(u32, &buf, x, .little);
    std.debug.print("little-endian bytes: {x}\n", .{buf});
    std.debug.print("read back as little: 0x{x}\n", .{std.mem.readInt(u32, &buf, .little)});
    std.debug.print("nativeToBig(0x{x}) = 0x{x}\n", .{ x, std.mem.nativeToBig(u32, x) });

    std.debug.print("\n== Parsing a binary header ==\n", .{});
    const bytes = [_]u8{ 'Z', 'T', 0x01, 0x00, 0x00, 0x00, 0x10, 0x00 };
    const h = parseHeader(&bytes);
    std.debug.print("magic={s} version={d} length={d}\n", .{ &h.magic, h.version, h.length });
}

const Auto = struct { a: u8, b: u32, c: u8 };
const Extern = extern struct { a: u8, b: u32, c: u8 };
/// 48 bits with no padding between fields. Its backing integer is a u48, and
/// in memory a u48 occupies 8 bytes (integers are stored in a power-of-two
/// number of bytes), so @sizeOf is 8 while @bitSizeOf is 48.
const Packed = packed struct { a: u8, b: u32, c: u8 };

/// 8 bits: bit 0 read, bit 1 write, bit 2 exec, bits 3-4 kind, 5-7 unused.
const Permissions = packed struct(u8) {
    read: bool,
    write: bool,
    exec: bool,
    kind: u2,
    _reserved: u3 = 0,
};

/// A 16-bit color: 5 bits blue (low), 6 bits green, 5 bits red (high).
const Rgb565 = packed struct(u16) {
    b: u5,
    g: u6,
    r: u5,
};

/// An imaginary file header: 2 magic bytes, a u16 version and a u32 length,
/// all little-endian. Reading field by field with readInt works on every
/// machine, whatever its own byte order.
const Header = struct {
    magic: [2]u8,
    version: u16,
    length: u32,
};

fn parseHeader(bytes: *const [8]u8) Header {
    return .{
        .magic = bytes[0..2].*,
        .version = std.mem.readInt(u16, bytes[2..4], .little),
        .length = std.mem.readInt(u32, bytes[4..8], .little),
    };
}

// =====================================================================
// Tests
// =====================================================================

test "layouts" {
    // extern follows C: 1 byte, 3 padding, 4 bytes, 1 byte, 3 padding.
    try std.testing.expectEqual(12, @sizeOf(Extern));
    try std.testing.expectEqual(4, @offsetOf(Extern, "b"));
    try std.testing.expectEqual(48, @bitSizeOf(Packed));
    try std.testing.expectEqual(1, @sizeOf(Permissions));
}

test "packed struct round trip" {
    const p: Permissions = .{ .read = true, .write = true, .exec = false, .kind = 3 };
    try std.testing.expectEqual(0b0001_1011, @backingInt(p));
    const back: Permissions = @bitCast(@as(u8, 0b0001_1011));
    try std.testing.expectEqual(p, back);
}

test "endianness helpers" {
    try std.testing.expectEqual(0x44332211, @byteSwap(@as(u32, 0x11223344)));
    const h = parseHeader(&.{ 'A', 'B', 2, 0, 0, 1, 0, 0 });
    try std.testing.expectEqual(2, h.version);
    try std.testing.expectEqual(256, h.length);
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: pack the three color channels into an Rgb565 value and return its
/// 16-bit backing integer. `r` and `b` are 0-31, `g` is 0-63.
/// Hint: build `Rgb565{ ... }` (use @intCast for the narrow fields), then
/// `@backingInt` or `@bitCast` it.
pub fn packRgb565(r: u8, g: u8, b: u8) error{Todo}!u16 {
    _ = r;
    _ = g;
    _ = b;
    return error.Todo;
}

/// Exercise 2.
/// TODO: read a big-endian u32 from the first four bytes of `bytes`.
/// Hint: `std.mem.readInt(u32, bytes[0..4], .big)`.
pub fn readBigU32(bytes: []const u8) error{Todo}!u32 {
    _ = bytes;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return true when `perms` has both `read` and `exec` set. Do it by
/// converting to the backing integer and testing the bits with a mask (bit 0
/// is read, bit 2 is exec), not by reading the fields.
/// Hint: `@backingInt(perms) & 0b101 == 0b101`.
pub fn canRunScript(perms: Permissions) error{Todo}!bool {
    _ = perms;
    return error.Todo;
}

test "exercise 1: packRgb565" {
    const got = packRgb565(31, 63, 31) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(0xFFFF, got);
    try std.testing.expectEqual(0xF800, try packRgb565(31, 0, 0));
    try std.testing.expectEqual(0x07E0, try packRgb565(0, 63, 0));
}

test "exercise 2: readBigU32" {
    const got = readBigU32(&.{ 0xDE, 0xAD, 0xBE, 0xEF, 0x00 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(0xDEADBEEF, got);
}

test "exercise 3: canRunScript" {
    const got = canRunScript(.{ .read = true, .write = false, .exec = true, .kind = 0 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expect(got);
    try std.testing.expect(!try canRunScript(.{ .read = true, .write = true, .exec = false, .kind = 3 }));
}
