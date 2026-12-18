// $NAME: a shared library with a C ABI (include/$ID.h is its interface).
//
// The functions are `extern "C"` (declared in the header, so their names are not mangled), `noexcept`, and
// catch what the standard library can throw (allocation), so no exception crosses the boundary.
#include "$ID.h"

#include <atomic>
#include <cstring>
#include <new>
#include <string>

namespace {

constexpr bool is_space(char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\f' || c == '\r';
}

}  // namespace

// A counter behind the opaque pointer; atomic, so one handle may be shared between threads.
struct $ID_Counter {
    std::atomic<int64_t> next;
};

uint32_t $ID_version(void) noexcept {
    return 1;
}

int64_t $ID_add(int64_t a, int64_t b) noexcept {
    // Unsigned arithmetic wraps; signed overflow would be undefined behavior.
    return static_cast<int64_t>(static_cast<uint64_t>(a) + static_cast<uint64_t>(b));
}

uint64_t $ID_fib(uint32_t n) noexcept {
    uint64_t a = 0, b = 1;
    for (uint32_t i = 0; i < n; ++i) {
        const uint64_t next = a + b;
        a = b;
        b = next;
    }
    return a;
}

// Adler-32 (RFC 1950): two running sums modulo 65521, reduced once per 5552 bytes (the most that fit in 32 bits).
uint32_t $ID_checksum(const uint8_t* data, size_t len) noexcept {
    constexpr uint32_t mod = 65521;
    uint32_t a = 1, b = 0;
    while (data != nullptr && len > 0) {
        const size_t n = len < 5552 ? len : 5552;
        for (size_t i = 0; i < n; ++i) {
            a += data[i];
            b += a;
        }
        a %= mod;
        b %= mod;
        data += n;
        len -= n;
    }
    return (b << 16) | a;
}

size_t $ID_word_count(const char* utf8, size_t len) noexcept {
    size_t words = 0;
    bool inside = false;
    for (size_t i = 0; utf8 != nullptr && i < len; ++i) {
        const bool word_char = !is_space(utf8[i]);
        words += word_char && !inside;
        inside = word_char;
    }
    return words;
}

int $ID_stats(const double* values, size_t count, $ID_Stats* out) noexcept {
    if (out == nullptr) return 2;
    if (count == 0) return 1;
    if (values == nullptr) return 2;
    double lo = values[0], hi = values[0], sum = 0;
    for (size_t i = 0; i < count; ++i) {
        lo = values[i] < lo ? values[i] : lo;
        hi = values[i] > hi ? values[i] : hi;
        sum += values[i];
    }
    *out = {lo, hi, sum / static_cast<double>(count)};
    return 0;
}

$ID_Counter* $ID_counter_new(int64_t start) noexcept {
    return new (std::nothrow) $ID_Counter{{start}};
}

int64_t $ID_counter_next($ID_Counter* counter) noexcept {
    return counter == nullptr ? 0 : counter->next.fetch_add(1, std::memory_order_relaxed);
}

void $ID_counter_free($ID_Counter* counter) noexcept {
    delete counter;
}

char* $ID_greet(const char* name) noexcept {
    try {
        const std::string text = std::string("Hello, ") + (name != nullptr ? name : "world") + "!";
        char* out = new char[text.size() + 1];
        std::memcpy(out, text.c_str(), text.size() + 1);
        return out;
    } catch (...) {
        return nullptr;
    }
}

void $ID_string_free(char* s) noexcept {
    delete[] s;
}
