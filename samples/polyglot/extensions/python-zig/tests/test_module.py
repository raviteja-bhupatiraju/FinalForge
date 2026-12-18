"""Tests of the python_zig module (written in Zig): `zig build test` builds it,
then runs them with pytest."""

import pytest

import python_zig


def test_word_count():
    assert python_zig.word_count("one two  three\n") == 3
    assert python_zig.word_count("") == 0


def test_word_count_wants_a_str():
    with pytest.raises(TypeError):
        python_zig.word_count(42)


def test_checksum_of_bytes_and_str_agree():
    # FNV-1a, 32 bits: the empty input is the offset basis.
    assert python_zig.checksum(b"") == 2166136261
    assert python_zig.checksum(b"hello") == 0x4F9F2CAB
    assert python_zig.checksum("hello") == python_zig.checksum(b"hello")
    assert python_zig.checksum(bytearray(b"hello")) == python_zig.checksum(memoryview(b"hello"))


def test_checksum_of_non_bytes_is_a_type_error():
    with pytest.raises(TypeError):
        python_zig.checksum(3.5)


def test_stats():
    assert python_zig.stats([1, 2, 3, 6]) == {"count": 4, "mean": 3.0, "min": 1.0, "max": 6.0}


def test_stats_of_an_empty_list_raises_value_error():
    with pytest.raises(ValueError, match="empty"):
        python_zig.stats([])


def test_stats_of_non_numbers_raises_type_error():
    with pytest.raises(TypeError):
        python_zig.stats([1, "two"])


def test_checksum_of_a_large_buffer():
    # Hashed with the GIL released; the result is the same.
    data = bytes(range(256)) * 4096
    assert python_zig.checksum(data) == python_zig.checksum(bytearray(data))


def test_stats_takes_any_iterable():
    assert python_zig.stats(x * 1.5 for x in range(1, 4))["max"] == 4.5


def test_counter():
    c = python_zig.Counter(5, step=2)
    assert c.increment() == 7
    assert c.increment() == 9
    assert c.value == 9
    assert repr(c) == "Counter(value=9, step=2)"
    c.reset()
    assert c.value == 5
    assert python_zig.Counter().increment() == 1


def test_counter_value_is_read_only():
    with pytest.raises(AttributeError):
        python_zig.Counter().value = 3


def test_counter_step_zero_raises_value_error():
    with pytest.raises(ValueError, match="step must not be 0"):
        python_zig.Counter(step=0)


def test_counter_arguments_are_checked():
    with pytest.raises(TypeError):
        python_zig.Counter("five")
