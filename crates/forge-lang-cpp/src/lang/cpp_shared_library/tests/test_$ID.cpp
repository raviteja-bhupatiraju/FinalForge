// Calls the library through its C header, as any C or C++ program would (`ctest --test-dir build`).
#include <cstdio>
#include <cstdlib>
#include <cstring>

#include "$ID.h"

static int failures = 0;

#define CHECK(cond)                                                                \
    do {                                                                           \
        if (!(cond)) {                                                             \
            std::fprintf(stderr, "%s:%d: check failed: %s\n", __FILE__, __LINE__, #cond); \
            ++failures;                                                            \
        }                                                                          \
    } while (false)

static size_t words(const char* s) {
    return $ID_word_count(s, std::strlen(s));
}

int main() {
    CHECK($ID_version() == 1);
    CHECK($ID_add(2, 3) == 5);
    CHECK($ID_add(INT64_MAX, 1) == INT64_MIN);
    CHECK($ID_fib(10) == 55);
    CHECK($ID_fib(93) == 12200160415121876738ULL);

    CHECK($ID_checksum(reinterpret_cast<const uint8_t*>("abc"), 3) == 0x024d0127u);  // Adler-32
    CHECK($ID_checksum(nullptr, 0) == 1);

    CHECK(words("a b  c") == 3);
    CHECK(words("  \t\n") == 0);
    CHECK($ID_word_count(nullptr, 0) == 0);

    const double values[] = {1.0, 2.0, 3.0};
    $ID_Stats st{};
    CHECK($ID_stats(values, 3, &st) == 0);
    CHECK(st.min == 1.0 && st.max == 3.0 && st.mean == 2.0);
    CHECK($ID_stats(values, 0, &st) == 1);
    CHECK($ID_stats(nullptr, 3, &st) == 2);
    CHECK($ID_stats(values, 3, nullptr) == 2);

    $ID_Counter* counter = $ID_counter_new(5);
    CHECK($ID_counter_next(counter) == 5);
    CHECK($ID_counter_next(counter) == 6);
    CHECK($ID_counter_next(counter) == 7);
    $ID_counter_free(counter);
    $ID_counter_free(nullptr);
    CHECK($ID_counter_next(nullptr) == 0);

    char* hello = $ID_greet("Ada");
    CHECK(hello != nullptr && std::strcmp(hello, "Hello, Ada!") == 0);
    $ID_string_free(hello);
    char* world = $ID_greet(nullptr);
    CHECK(world != nullptr && std::strcmp(world, "Hello, world!") == 0);
    $ID_string_free(world);
    $ID_string_free(nullptr);

    return failures == 0 ? EXIT_SUCCESS : EXIT_FAILURE;
}
